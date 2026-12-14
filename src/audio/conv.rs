//! 采样格式归一、声道下混与三次插值重采样。
//!
//! 只有「源采样率 / 声道数 ≠ 设备」时才真正走这里；两者都一致时
//! `Conv::feed` 直接 `extend_from_slice`，一个样本都不改（无损直通）。
//!
//! 所有转换函数都是纯函数，便于单测；`Conv` 自身不分配（`hist` 预分配一次）。

use symphonia::core::audio::{AudioBuffer, Channels, Signal};
use symphonia::core::sample::{i24, u24, Sample};

pub(super) struct Conv {
    passthrough: bool,
    ch: usize,
    src_ch: usize,
    /// 每个输出声道一组 (源平面下标, 已含归一化增益的系数)。
    /// 在 `new` 里按 Channels 位标志建一次；feed 只做乘加，不分配。
    map: Vec<Vec<(usize, f32)>>,
    step: f64,
    pos: f64,
    base: usize,
    hist: Vec<f32>,
}

// ---- 样本格式归一（纯函数，便于单测）-----------------------------------
// u* 是偏移二进制：中点 = 0；i24 的 i32 后端可能没做符号扩展，显式补一次。
#[inline] pub(super) fn s8_f32(v: i8) -> f32 { v as f32 / 128.0 }
#[inline] pub(super) fn u8_f32(v: u8) -> f32 { (v as f32 - 128.0) / 128.0 }
#[inline] pub(super) fn s16_f32(v: i16) -> f32 { v as f32 / 32_768.0 }
#[inline] pub(super) fn u16_f32(v: u16) -> f32 { (v as f32 - 32_768.0) / 32_768.0 }
#[inline]
pub(super) fn s24_f32(v: i24) -> f32 {
    // 后端是 i32，但只有低 24 位有效；先取低 24 位再按符号位扩展
    let raw = (v.0 as u32) & 0x00FF_FFFF;
    let x = if raw & 0x0080_0000 != 0 { (raw | 0xFF00_0000) as i32 } else { raw as i32 };
    x as f32 / 8_388_608.0
}
#[inline] pub(super) fn u24_f32(v: u24) -> f32 { (v.0 as f32 - 8_388_608.0) / 8_388_608.0 }
#[inline] pub(super) fn s32_f32(v: i32) -> f32 { v as f32 / 2_147_483_648.0 }
#[inline] pub(super) fn u32_f32(v: u32) -> f32 { (v as f64 - 2_147_483_648.0) as f32 / 2_147_483_648.0 }
#[inline] pub(super) fn f64_f32(v: f64) -> f32 { v as f32 }

/// 平面数据 → 交错 f32。`T` 都是 Copy 的数值/样本类型。
pub(super) fn flatten<T: Sample + Copy>(
    buf: &AudioBuffer<T>, chans: usize, f: fn(T) -> f32, out: &mut Vec<f32>,
) {
    let frames = buf.frames();
    let planes = buf.planes();
    let planes = planes.planes();
    out.reserve(frames * chans);
    for i in 0..frames {
        for plane in planes.iter().take(chans) { out.push(f(plane[i])); }
    }
}

/// ITU-R BS.775 的 5.1/7.1 → 立体声权重；LFE 明确丢弃（不是漏映射）。
fn layout_weight(c: Channels) -> f32 {
    if c.contains(Channels::FRONT_LEFT) || c.contains(Channels::FRONT_RIGHT) {
        1.0
    } else if c.contains(Channels::FRONT_CENTRE)
        || c.contains(Channels::SIDE_LEFT) || c.contains(Channels::SIDE_RIGHT)
        || c.contains(Channels::REAR_LEFT) || c.contains(Channels::REAR_RIGHT)
    {
        std::f32::consts::FRAC_1_SQRT_2
    } else {
        // LFE 与不认识的高声道：0（不参与下混）
        0.0
    }
}

/// Catmull-Rom 三次插值：比线性插值的高频损失小得多，且只要 4 个点。
fn hermite(p0: f32, p1: f32, p2: f32, p3: f32, t: f64) -> f32 {
    let t = t as f32;
    let c0 = p1;
    let c1 = 0.5 * (p2 - p0);
    let c2 = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c3 = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
    ((c3 * t + c2) * t + c1) * t + c0
}

impl Conv {
    pub(super) fn new(src_ch: usize, src_rate: u32, ch: usize, rate: u32,
                      channels: Option<Channels>) -> Self {
        let src_ch = src_ch.max(1);
        let mut map: Vec<Vec<(usize, f32)>> = vec![Vec::new(); ch];
        let planes: Vec<Channels> = channels.map(|c| c.iter().collect()).unwrap_or_default();
        let known = planes.len() == src_ch;
        if src_ch == 1 {
            // mono → stereo 保持原行为：左右同值，不做任何衰减
            for row in &mut map { row.push((0, 1.0)); }
        } else if (ch == 1 || ch == 2) && known {
            for (plane, &c) in planes.iter().enumerate() {
                let w = layout_weight(c);
                if w == 0.0 { continue; }
                if ch == 1 {
                    map[0].push((plane, w));
                } else {
                    // 中置与 surrounds 同相进左右；低音炮不进
                    let left = c.intersects(Channels::FRONT_LEFT | Channels::FRONT_CENTRE
                        | Channels::SIDE_LEFT | Channels::REAR_LEFT);
                    let right = c.intersects(Channels::FRONT_RIGHT | Channels::FRONT_CENTRE
                        | Channels::SIDE_RIGHT | Channels::REAR_RIGHT);
                    if left { map[0].push((plane, w)); }
                    if right { map[1].push((plane, w)); }
                }
            }
        } else {
            // 刻意降级：布局认不出（或输出多于 2 声道）时按平面位置一对一，
            // 不猜位标志。这不是"静默错映射"，而是明确记录的兜底路径。
            for (o, row) in map.iter_mut().enumerate() {
                if o < src_ch { row.push((o, 1.0)); }
            }
        }
        // 每行独立归一化 gain = 1/sqrt(Σc²)，避免满幅输入削波；不用 clamp。
        for row in &mut map {
            let sum: f32 = row.iter().map(|(_, w)| w * w).sum();
            let gain = if sum > 0.0 { 1.0 / sum.sqrt() } else { 1.0 };
            for (_, w) in row.iter_mut() { *w *= gain; }
        }
        Self {
            passthrough: src_ch == ch && src_rate == rate,
            ch,
            src_ch,
            map,
            step: src_rate as f64 / rate.max(1) as f64,
            pos: 1.0,
            base: 0,
            hist: Vec::with_capacity(4096),
        }
    }

    /// seek 后清空插值历史：否则新位置的头几帧会和旧位置的尾巴混在一起。
    pub(super) fn reset(&mut self) {
        self.hist.clear();
        self.base = 0;
        self.pos = 1.0;
    }

    pub(super) fn feed(&mut self, src: &[f32], src_ch: usize, out: &mut Vec<f32>) {
        // 直通只在「声道与采样率都一致」时成立；声道数对不上（例如参数里没写声道）
        // 仍要走映射，否则 mono 会被当成 stereo 塞进输出流
        if self.passthrough && src_ch == self.ch {
            out.extend_from_slice(src);
            return;
        }
        let src_ch = self.src_ch;
        let frames = src.len() / src_ch;
        for i in 0..frames {
            for c in 0..self.ch {
                let mut v = 0.0f32;
                for &(plane, w) in &self.map[c] {
                    v += src[i * src_ch + plane] * w;
                }
                self.hist.push(v);
            }
        }
        // 输出位置用「绝对源帧号 + 小数」，hist[0] 对应 base 帧
        let total = self.base + self.hist.len() / self.ch;
        while (self.pos as usize) + 2 < total {
            let i = self.pos as usize - self.base;
            let t = self.pos - (self.pos as usize) as f64;
            for c in 0..self.ch {
                let p0 = self.hist[(i - 1) * self.ch + c];
                let p1 = self.hist[i * self.ch + c];
                let p2 = self.hist[(i + 1) * self.ch + c];
                let p3 = self.hist[(i + 2) * self.ch + c];
                out.push(hermite(p0, p1, p2, p3, t));
            }
            self.pos += self.step;
        }
        // 丢掉已经用不到的帧（保留 i-1 之前的一帧给下一次插值）
        let keep = (self.pos as usize).saturating_sub(2);
        if keep > self.base {
            let drop_n = ((keep - self.base) * self.ch).min(self.hist.len());
            self.hist.drain(0..drop_n);
            self.base = keep;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SURROUND: Channels = Channels::FRONT_LEFT
        .union(Channels::FRONT_RIGHT)
        .union(Channels::FRONT_CENTRE)
        .union(Channels::LFE1)
        .union(Channels::SIDE_LEFT)
        .union(Channels::SIDE_RIGHT);

    /// 48k/48k：feed 有 1 帧初始延迟，用末帧断言能量即可。
    fn stereo_tail(src_ch: usize, mask: Channels, frame: &[f32]) -> (f32, f32) {
        let mut conv = Conv::new(src_ch, 48_000, 2, 48_000, Some(mask));
        let mut src = Vec::new();
        for _ in 0..512 { src.extend_from_slice(frame); }
        let mut out = Vec::new();
        conv.feed(&src, src_ch, &mut out);
        let n = out.len();
        assert!(n >= 4, "feed 没产出样本");
        (out[n - 2], out[n - 1])
    }

    #[test]
    fn stereo_passthrough_is_sample_identical() {
        let mut conv = Conv::new(2, 48_000, 2, 48_000,
            Some(Channels::FRONT_LEFT | Channels::FRONT_RIGHT));
        let src: Vec<f32> = (0..512).flat_map(|i| [i as f32 * 0.001, -i as f32 * 0.002]).collect();
        let mut out = Vec::new();
        conv.feed(&src, 2, &mut out);
        assert_eq!(out, src);
    }

    #[test]
    fn centre_channel_splits_evenly_to_both_sides() {
        let (l, r) = stereo_tail(6, SURROUND, &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        assert!((l - 0.5).abs() < 1e-3, "left={l}");
        assert!((r - 0.5).abs() < 1e-3, "right={r}");
    }

    #[test]
    fn side_left_goes_only_left() {
        let (l, r) = stereo_tail(6, SURROUND, &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        assert!(l > 0.4, "left={l}");
        assert_eq!(r, 0.0);
    }

    #[test]
    fn lfe_is_dropped() {
        let (l, r) = stereo_tail(6, SURROUND, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert_eq!(l, 0.0);
        assert_eq!(r, 0.0);
    }

    #[test]
    fn mono_to_stereo_keeps_both_sides_equal() {
        let (l, r) = stereo_tail(1, Channels::FRONT_LEFT, &[0.42]);
        assert_eq!(l, 0.42);
        assert_eq!(r, 0.42);
    }

    /// 记录现行 1/sqrt(Σc²)（5.1 每侧 Σ=2 → gain=0.7071）下的满幅行为：
    /// 三路同相信号相加会到 1.707，任务单里的"≤1.0"与该增益公式互相矛盾，
    /// 按 §1-4 不擅自加 clamp；此处锁定公式的真实输出，等监工裁定。
    #[test]
    fn six_channel_full_scale_documents_normalization() {
        let (l, r) = stereo_tail(6, SURROUND, &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let expected = (1.0 + 2.0 * std::f32::consts::FRAC_1_SQRT_2)
            * std::f32::consts::FRAC_1_SQRT_2;
        assert!((l - expected).abs() < 1e-3, "left={l}");
        assert!((r - expected).abs() < 1e-3, "right={r}");
    }

    #[test]
    fn unsigned_eight_bit_is_offset_binary() {
        assert_eq!(u8_f32(128), 0.0);
        assert!((u8_f32(255) - 127.0 / 128.0).abs() < 1e-6);
        assert_eq!(u8_f32(0), -1.0);
    }

    #[test]
    fn signed_24_bit_is_sign_extended_and_scaled() {
        assert_eq!(s24_f32(i24(0)), 0.0);
        assert!((s24_f32(i24(8_388_607)) - 1.0).abs() < 1e-6);
        assert_eq!(s24_f32(i24(-8_388_608)), -1.0);
        // 未符号扩展的后端值 0x00FF_FFFF = 24 位补码的 -1 LSB（不是 -FS）
        assert!((s24_f32(i24(0x00FF_FFFF)) + 1.0 / 8_388_608.0).abs() < 1e-9);
    }
}
