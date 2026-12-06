//! 解码线程：symphonia 逐包解码 → 归一化 f32 → 下混/重采样 → 无锁环。
//!
//! 只依赖 std / cpal / symphonia，不碰 Win32，也不碰 UI。

use std::fs::File;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use symphonia::core::audio::AudioBufferRef;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use super::conv::{
    f64_f32, flatten, s16_f32, s24_f32, s32_f32, s8_f32, u16_f32, u24_f32, u32_f32, u8_f32, Conv,
};
use super::{DecodeTask, Shared, ERR_DECODE, NO_SEEK};

pub(super) fn decoder_thread(rx: Receiver<DecodeTask>, shared: Arc<Shared>,
                             on_thread: impl Fn()) {
    // 平台相关的线程优先级由调用方给（audio 模块只允许 std / cpal / symphonia）
    on_thread();
    while let Ok((gen, path)) = rx.recv() {
        // gen 由投递方确定：不能用 `shared.gen` 的当前值，否则快速连切会放错曲目
        shared.reset_for_track();

        let file = match File::open(&path) {
            Ok(f) => f,
            Err(_) => {
                // 打不开文件：交给 UI 提示，不要静默当成"放完了"
                shared.err.store(ERR_DECODE, Ordering::Relaxed);
                shared.ended.store(true, Ordering::Relaxed);
                continue;
            }
        };
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        // 探测提示按真实扩展名给：写死 "flac" 会让 mp3/m4a/ogg 全部探测失败
        let mut hint = Hint::new();
        if let Some(ext) = std::path::Path::new(&path).extension().and_then(|e| e.to_str()) {
            hint.with_extension(&ext.to_ascii_lowercase());
        }
        let probed = match symphonia::default::get_probe().format(
            &hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
            Ok(p) => p,
            Err(_) => {
                shared.err.store(ERR_DECODE, Ordering::Relaxed);
                shared.ended.store(true, Ordering::Relaxed);
                continue;
            }
        };
        let mut format = probed.format;
        let track = match format.default_track() {
            Some(t) => t,
            None => {
                shared.err.store(ERR_DECODE, Ordering::Relaxed);
                shared.ended.store(true, Ordering::Relaxed);
                continue;
            }
        };
        let tid = track.id;
        let params = track.codec_params.clone();
        let mut decoder = match symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default()) {
            Ok(d) => d,
            Err(_) => {
                shared.err.store(ERR_DECODE, Ordering::Relaxed);
                shared.ended.store(true, Ordering::Relaxed);
                continue;
            }
        };

        let src_ch = params.channels.map(|c| c.count()).unwrap_or(2).max(1);
        let src_rate = params.sample_rate.unwrap_or(48_000).max(8_000);
        // 总样本数 → 毫秒（FLAC/ALAC 有，多数 mp3 没有）；只做参考，
        // 自动续播以 total_out 为准，所以这里拿不到也不影响切歌
        let dur_ms = params.n_frames
            .map(|n| n.saturating_mul(1000) / src_rate as u64)
            .unwrap_or(0);
        shared.duration_ms.store(dur_ms, Ordering::Relaxed);

        let out_rate = shared.out_rate.load(Ordering::Relaxed).max(8_000);
        let out_ch = shared.out_ch.load(Ordering::Relaxed).max(1) as usize;
        let mut conv = Conv::new(src_ch, src_rate, out_ch, out_rate, params.channels);
        let mut pcm: Vec<f32> = Vec::new();
        let mut res: Vec<f32> = Vec::new();

        loop {
            if shared.gen.load(Ordering::Relaxed) != gen { break; }

            // 跳转请求：symphonia 直接 seek，再把时钟设到目标位置
            let req = shared.seek_req.swap(NO_SEEK, Ordering::Relaxed);
            if req != NO_SEEK {
                let secs = req as f64 / 1000.0;
                let seeked = format.seek(SeekMode::Accurate, SeekTo::Time {
                    time: Time::from(secs),
                    track_id: Some(tid),
                });
                if seeked.is_ok() {
                    decoder.reset();
                    conv.reset();
                    let target = req
                        .saturating_mul(out_rate as u64)
                        .saturating_mul(out_ch as u64) / 1000;
                    shared.elapsed.store(target as usize, Ordering::Relaxed);
                    // 解码端的总长也跟着挪到新位置：否则跳转后判定"放完"会提前
                    shared.total_out.store(target as usize, Ordering::Relaxed);
                }
            }

            let packet = match format.next_packet() { Ok(p) => p, Err(_) => break };
            if packet.track_id() != tid { continue; }
            let decoded = match decoder.decode(&packet) { Ok(d) => d, Err(_) => continue };
            let chans = decoded.spec().channels.count();
            pcm.clear();
            // 所有 symphonia 样本格式都归一到 f32；不再有 `_ => continue`
            // 静默丢整包（那会表现为"能播但没声/进度不走"）。
            match decoded {
                AudioBufferRef::U8(buf) => flatten(buf.as_ref(), chans, u8_f32, &mut pcm),
                AudioBufferRef::U16(buf) => flatten(buf.as_ref(), chans, u16_f32, &mut pcm),
                AudioBufferRef::U24(buf) => flatten(buf.as_ref(), chans, u24_f32, &mut pcm),
                AudioBufferRef::U32(buf) => flatten(buf.as_ref(), chans, u32_f32, &mut pcm),
                AudioBufferRef::S8(buf) => flatten(buf.as_ref(), chans, s8_f32, &mut pcm),
                AudioBufferRef::S16(buf) => flatten(buf.as_ref(), chans, s16_f32, &mut pcm),
                AudioBufferRef::S24(buf) => flatten(buf.as_ref(), chans, s24_f32, &mut pcm),
                AudioBufferRef::S32(buf) => flatten(buf.as_ref(), chans, s32_f32, &mut pcm),
                AudioBufferRef::F32(buf) => flatten(buf.as_ref(), chans, |v| v, &mut pcm),
                AudioBufferRef::F64(buf) => flatten(buf.as_ref(), chans, f64_f32, &mut pcm),
            }
            res.clear();
            conv.feed(&pcm, chans, &mut res);
            if !res.is_empty() && !shared.push_slice(&res, gen) { break; }
        }
        // 只有还是当前曲目才算「放完」；被切歌时 gen 已经变了
        if shared.gen.load(Ordering::Relaxed) == gen {
            shared.ended.store(true, Ordering::Relaxed);
        }
    }
}
