//! cpal 输出流：实时回调只做「取环 → 增益 → 淡入淡出」，不等锁、不分配。
//!
//! 设备丢失（拔耳机 / 驱动重置）时只记 `stream_dead`，由 UI 线程重建流；
//! 实时回调里绝不能做 IO 或日志。

use std::sync::atomic::Ordering;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, StreamTrait};

use super::{Shared, ERR_OPEN, ERR_STREAM};

/// 一次回调是否记 1 次欠载：
/// - `0 < got < len`：部分欠载，记 1 次；
/// - `got == 0`：只有还在播放且并非正常 EOF 才记 1 次；
/// - 满帧 / 暂停 / EOF：记 0 次。
///
/// 旧实现在 got==0 时两个分支各加一次，污染 underruns 判读。
fn count_underrun(playing: bool, ended: bool, got: usize, len: usize) -> bool {
    playing && if got == 0 { !ended } else { got < len }
}

/// 按设备默认配置建一条输出流并立刻 `play()`。
/// 失败返回 `None`，并把错误码写进 `shared.err`。
pub(super) fn build_output(
    device: &cpal::Device,
    shared: &Arc<Shared>,
    out_rate: u32,
    out_ch: u16,
    buffer: u32,
) -> Option<cpal::Stream> {
    let cfg = cpal::StreamConfig {
        channels: out_ch,
        sample_rate: out_rate,
        buffer_size: if buffer > 0 { cpal::BufferSize::Fixed(buffer) } else { cpal::BufferSize::Default },
    };
    let cb = shared.clone();
    let mut cur_gain: f32 = 0.0;
    // 欠载恢复增益：断点之后 4ms 内拉回满幅，避免"零 → 满幅"的硬边
    let mut xrun_gain: f32 = 1.0;
    let mut last_gen: usize = usize::MAX;
    let mut last_epoch: u32 = u32::MAX;
    // 断点淡出 / 恢复都只做 4ms：足够消掉"啪"，又不会被听成渐弱
    let xrun_ramp = (0.004 * out_rate as f32 * out_ch as f32).max(1.0);
    let xrun_step = 1.0 / xrun_ramp;
    let callback = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
        let fade = cb.fade_ms.load(Ordering::Relaxed);
        let step = if fade == 0 {
            1.0
        } else {
            1.0 / ((fade as f32 * 0.001 * out_rate as f32 * out_ch as f32).max(1.0))
        };
        let vol = cb.get_volume();
        let rg = cb.get_rg();
        let playing = cb.playing.load(Ordering::Relaxed);
        let g = cb.gen.load(Ordering::Relaxed);
        if g != last_gen {
            // 换曲：丢掉上一首还在环里的样本（读指针只有回调写，O(1)）
            last_gen = g;
            cur_gain = 0.0;
            xrun_gain = 0.0;
            cb.ring.clear();
        }
        // seek：UI 只自增序号，真正的丢弃在这里做
        let ep = cb.flush_epoch.load(Ordering::Acquire);
        if ep != last_epoch {
            last_epoch = ep;
            cb.ring.clear();
            xrun_gain = 0.0;
        }
        let target = if playing { 1.0 } else { 0.0 };
        // 暂停时还要继续取 150ms 数据做淡出，否则"啪"一下就断
        let drain = cur_gain > 0.0001;
        let mut got = 0usize;
        if playing || drain {
            // 实时安全：不等待、不分配、不加锁。环空就填静音并计欠载。
            got = cb.ring.pop(data);
        }
        if got < data.len() {
            // 数据不够这一次输出：把已经拿到的最后 4ms 收到 0，剩下填静音。
            // 以前这里是硬切，边界必然带一声"咔"。
            let n = (xrun_ramp as usize).min(got);
            for i in 0..n {
                data[got - n + i] *= 1.0 - (i + 1) as f32 / n as f32;
            }
            if playing {
                // 恢复增益归零：淡出行为与以前一致，计数则走唯一入口
                xrun_gain = 0.0;
            }
            if count_underrun(playing, cb.ended.load(Ordering::Relaxed), got, data.len()) {
                cb.underruns.fetch_add(1, Ordering::Relaxed);
            }
        }
        for v in data[..got].iter_mut() {
            if cur_gain < target { cur_gain = (cur_gain + step).min(target); }
            else if cur_gain > target { cur_gain = (cur_gain - step).max(target); }
            if xrun_gain < 1.0 { xrun_gain = (xrun_gain + xrun_step).min(1.0); }
            *v *= vol * cur_gain * rg * xrun_gain;
        }
        for v in data[got..].iter_mut() { *v = 0.0; }
        // 没数据可放时直接归零：否则 drain 永远为真，每帧白读一次环
        if !playing && got == 0 { cur_gain = 0.0; }
        if got > 0 {
            cb.elapsed.fetch_add(got, Ordering::Relaxed);
        }
        // got==0 的计数已在上面的欠载分支完成，这里不再加，避免一次回调记两次
    };
    // 设备层错误（拔耳机 / 驱动重置）只记错误码，由 UI 线程取走并重建；
    // 这里绝不能 eprintln（实时回调里做 IO 会拖慢音频线程）。
    let err_cb = shared.clone();
    // 类型由 `build_output_stream` 的签名推导，不写死 cpal 的错误类型名
    let err_fn = move |_e| {
        err_cb.stream_dead.store(true, Ordering::Relaxed);
        err_cb.err.store(ERR_STREAM, Ordering::Relaxed);
    };
    match device.build_output_stream(cfg, callback, err_fn, None) {
        Ok(stream) => {
            let _ = stream.play();
            Some(stream)
        }
        Err(_) => {
            shared.err.store(ERR_OPEN, Ordering::Relaxed);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::count_underrun;

    #[test]
    fn underrun_counts_once_per_callback() {
        assert!(count_underrun(true, false, 0, 480));      // 空环
        assert!(count_underrun(true, false, 120, 480));    // 部分欠载
        assert!(!count_underrun(true, false, 480, 480));   // 满帧
        assert!(!count_underrun(true, true, 0, 480));      // 正常 EOF
        assert!(!count_underrun(false, false, 0, 480));    // 暂停
        assert!(!count_underrun(false, false, 120, 480));  // 暂停 + 部分
    }
}
