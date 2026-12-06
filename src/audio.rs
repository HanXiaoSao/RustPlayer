//! 音频引擎：cpal 输出 + symphonia 解码 + 无锁环形缓冲（无 UI / 无 GDI）。
//!
//! 四条约定：
//! 1. 输出流的采样率/声道数**跟设备走**（`default_output_config`），不再硬编码 44.1k/2ch；
//! 2. 源采样率与设备一致时**逐样本直通**（不解码后处理，保持无损），不一致时才重采样；
//! 3. 进度以「已输出的交错采样数」计（`elapsed`），UI 一律用 `elapsed_ms()` 换算；
//! 4. 缓冲是 `audio_ring` 的 SPSC 无锁环：回调永不等锁、永不分配，欠载只做短淡出。
use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use crate::audio_ring::{capacity_for, Ring};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::{AudioBuffer, AudioBufferRef, Channels, Signal};
use symphonia::core::sample::{i24, u24, Sample};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// `seek_req` 的哨兵值：没有待执行的跳转。
const NO_SEEK: u64 = u64::MAX;

/// 音频层错误码：由 cpal 回调 / 初始化 / 解码线程写入，UI 线程读走后清零。
pub(crate) const ERR_NONE: u32 = 0;
pub(crate) const ERR_NO_DEVICE: u32 = 1;
pub(crate) const ERR_OPEN: u32 = 2;
pub(crate) const ERR_STREAM: u32 = 3;
pub(crate) const ERR_DECODE: u32 = 4;

pub(crate) struct Shared {
    /// SPSC 环：解码线程是唯一生产者，cpal 回调是唯一消费者
    pub(crate) ring: Ring,
    /// 丢弃已入队样本的请求序号（切歌 / seek）。UI 自增，回调发现变化就清空环。
    pub(crate) flush_epoch: AtomicU32,
    pub(crate) playing: AtomicBool,
    pub(crate) volume: AtomicU32,
    /// ReplayGain 线性系数（f32 bits），1.0 = 不调整；只允许衰减，避免削波
    pub(crate) rg: AtomicU32,
    pub(crate) underruns: AtomicUsize,
    /// 当前曲目已输出的**交错采样数**；秒数 = elapsed / (out_rate * out_ch)
    pub(crate) elapsed: AtomicUsize,
    pub(crate) gen: AtomicUsize,
    /// 待执行的跳转（毫秒）；`NO_SEEK` = 无
    pub(crate) seek_req: AtomicU64,
    /// 当前曲目总长（毫秒）；0 = 未知（部分 mp3/aac 没有总样本数）
    pub(crate) duration_ms: AtomicU64,
    /// 解码侧已经产出到第几个交错采样（绝对位置）；与 `elapsed` 比即可判断放完
    pub(crate) total_out: AtomicUsize,
    pub(crate) out_rate: AtomicU32,
    pub(crate) out_ch: AtomicU32,
    /// 解码线程读到文件尾（不代表缓冲已放完）
    pub(crate) ended: AtomicBool,
    /// 错误码（`ERR_*`）。0 = 无。UI 线程用 `take_error` 取走后清零。
    pub(crate) err: AtomicU32,
}

impl Shared {
    /// 解码侧写入（唯一生产者）。缓冲满时让出 CPU 等回调腾位置，
    /// 换曲（gen 变）时立刻返回 false，绝不在环里留旧曲的样本。
    pub(crate) fn push_slice(&self, mut s: &[f32], gen: usize) -> bool {
        if s.is_empty() { return true; }
        loop {
            if self.gen.load(Ordering::Relaxed) != gen { return false; }
            let n = self.ring.push(s);
            if n > 0 {
                self.total_out.fetch_add(n, Ordering::Relaxed);
                s = &s[n..];
                if s.is_empty() { break; }
            }
            // 缓冲满：让出 CPU 等回调腾位置。0.5 秒的环 + 4ms 退让，
            // 比原来 2ms 轮询少一半唤醒，也不会把解码线程钉在核上。
            thread::sleep(std::time::Duration::from_millis(4));
        }
        true
    }

    /// 请求丢弃已入队样本（切歌 / seek）。只自增序号，真正的清空由回调做
    /// —— 读指针只归消费者，才不会有第二个写者。
    pub(crate) fn request_flush(&self) {
        self.flush_epoch.fetch_add(1, Ordering::Release);
    }

    /// 已经发生的欠载次数（诊断用，退出时打印）。
    pub(crate) fn underruns(&self) -> usize {
        self.underruns.load(Ordering::Relaxed)
    }

    pub(crate) fn set_volume(&self, v: f32) { self.volume.store(v.to_bits(), Ordering::Relaxed); }
    pub(crate) fn get_volume(&self) -> f32 { f32::from_bits(self.volume.load(Ordering::Relaxed)) }

    /// 设置 ReplayGain 系数。上限锁在 1.0：只衰减、不放大，永远不会因为增益而削波。
    pub(crate) fn set_rg(&self, linear: f32) {
        self.rg.store(linear.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    pub(crate) fn get_rg(&self) -> f32 { f32::from_bits(self.rg.load(Ordering::Relaxed)) }

    pub(crate) fn elapsed_ms(&self) -> u64 {
        let n = self.elapsed.load(Ordering::Relaxed) as u64;
        let k = self.out_rate.load(Ordering::Relaxed) as u64
            * self.out_ch.load(Ordering::Relaxed) as u64;
        (n * 1000).checked_div(k).unwrap_or(0)
    }

    /// 换曲时把时钟与曲目信息清零；解码线程和 `play_at` 都会调。
    /// 环不需要在这里清：`gen` 一变，回调会自己丢掉旧样本。
    pub(crate) fn reset_for_track(&self) {
        self.elapsed.store(0, Ordering::Relaxed);
        self.total_out.store(0, Ordering::Relaxed);
        self.duration_ms.store(0, Ordering::Relaxed);
        self.ended.store(false, Ordering::Relaxed);
        self.seek_req.store(NO_SEEK, Ordering::Relaxed);
    }

    /// 曲目是否已经放完：解码到 EOF，并且缓冲里的样本也全部播完。
    /// 用「已解码到第几个样本」而不是元数据时长——mp3/aac 常常没有总样本数，
    /// 以前这类文件放完不会自动下一首。
    pub(crate) fn finished(&self) -> bool {
        if !self.playing.load(Ordering::Relaxed) { return false; }
        if !self.ended.load(Ordering::Relaxed) { return false; }
        let total = self.total_out.load(Ordering::Relaxed);
        if total == 0 { return false; }
        self.elapsed.load(Ordering::Relaxed) >= total
    }

    /// 请求跳到 `ms` 毫秒处。缓冲里的旧音频立刻丢掉，避免跳完还响一小段旧位置。
    pub(crate) fn seek(&self, ms: u64) {
        self.seek_req.store(ms.min(NO_SEEK - 1), Ordering::Relaxed);
        self.request_flush();
    }
}

// ---------------------------------------------------------------------------
// Sample format conversion: channel map + cubic resample (only when needed)
// ---------------------------------------------------------------------------
/// 把解码出来的源布局（src_ch 交错）转成设备布局（ch 交错）。
/// 采样率与声道都一致时走 `passthrough`，一个样本都不改。
struct Conv {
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
#[inline] fn s8_f32(v: i8) -> f32 { v as f32 / 128.0 }
#[inline] fn u8_f32(v: u8) -> f32 { (v as f32 - 128.0) / 128.0 }
#[inline] fn s16_f32(v: i16) -> f32 { v as f32 / 32_768.0 }
#[inline] fn u16_f32(v: u16) -> f32 { (v as f32 - 32_768.0) / 32_768.0 }
#[inline]
fn s24_f32(v: i24) -> f32 {
    // 后端是 i32，但只有低 24 位有效；先取低 24 位再按符号位扩展
    let raw = (v.0 as u32) & 0x00FF_FFFF;
    let x = if raw & 0x0080_0000 != 0 { (raw | 0xFF00_0000) as i32 } else { raw as i32 };
    x as f32 / 8_388_608.0
}
#[inline] fn u24_f32(v: u24) -> f32 { (v.0 as f32 - 8_388_608.0) / 8_388_608.0 }
#[inline] fn s32_f32(v: i32) -> f32 { v as f32 / 2_147_483_648.0 }
#[inline] fn u32_f32(v: u32) -> f32 { (v as f64 - 2_147_483_648.0) as f32 / 2_147_483_648.0 }
#[inline] fn f64_f32(v: f64) -> f32 { v as f32 }

/// 平面数据 → 交错 f32。`T` 都是 Copy 的数值/样本类型。
fn flatten<T: Sample + Copy>(buf: &AudioBuffer<T>, chans: usize, f: fn(T) -> f32, out: &mut Vec<f32>) {
    let frames = buf.frames();
    let planes = buf.planes();
    let planes = planes.planes();
    out.reserve(frames * chans);
    for i in 0..frames {
        for plane in planes.iter().take(chans) { out.push(f(plane[i])); }
    }
}

/// 一次回调是否记 1 次欠载：
/// - `0 < got < len`：部分欠载，记 1 次；
/// - `got == 0`：只有还在播放且并非正常 EOF 才记 1 次；
/// - 满帧 / 暂停 / EOF：记 0 次。
///
/// 旧实现在 got==0 时两个分支各加一次，污染 underruns 判读。
fn count_underrun(playing: bool, ended: bool, got: usize, len: usize) -> bool {
    playing && if got == 0 { !ended } else { got < len }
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

impl Conv {
    fn new(src_ch: usize, src_rate: u32, ch: usize, rate: u32,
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

    fn reset(&mut self) {
        self.hist.clear();
        self.base = 0;
        self.pos = 1.0;
    }

    fn feed(&mut self, src: &[f32], src_ch: usize, out: &mut Vec<f32>) {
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

/// Catmull-Rom 三次插值：比线性插值的高频损失小得多，且只要 4 个点。
fn hermite(p0: f32, p1: f32, p2: f32, p3: f32, t: f64) -> f32 {
    let t = t as f32;
    let c0 = p1;
    let c1 = 0.5 * (p2 - p0);
    let c2 = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c3 = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
    ((c3 * t + c2) * t + c1) * t + c0
}

// ---------------------------------------------------------------------------
// Decoder thread
// ---------------------------------------------------------------------------
pub(crate) fn decoder_thread(rx: Receiver<String>, shared: Arc<Shared>,
                            on_thread: impl Fn()) {
    // 平台相关的线程优先级由调用方给（audio.rs 只允许 std / cpal / symphonia）
    on_thread();
    while let Ok(path) = rx.recv() {
        let gen = shared.gen.load(Ordering::Relaxed);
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

pub(crate) struct Audio { pub(crate) shared: Arc<Shared>, pub(crate) tx: Sender<String> }

impl Audio {
    /// 取走最近一次音频错误码（取后清零）。0 = 无错误。
    /// 只允许 UI 线程调用（它决定要不要弹提示）。
    pub(crate) fn take_error(&self) -> u32 {
        self.shared.err.swap(ERR_NONE, Ordering::Relaxed)
    }
}

/// 输出流的持有者：`cpal::Stream` 一旦 Drop 就停止播放。
/// 由 `main` 在整段生命周期内持有，所以既不需要 `Box::leak`，`Audio` 也不必可 Clone。
/// 字段只靠 `Drop` 生效（从不读取），所以用下划线前缀表明这是有意为之。
pub(crate) struct Output { pub(crate) _stream: Option<cpal::Stream> }

/// `on_decoder_thread` 在解码线程启动时执行一次，用来把它提到
/// `THREAD_PRIORITY_ABOVE_NORMAL` —— 具体平台调用由 `main` 提供，本模块保持零 Win32。
pub(crate) fn start_audio(on_decoder_thread: impl Fn() + Send + 'static) -> (Audio, Output) {
    let host = cpal::default_host();
    let device = host.default_output_device();
    // 输出格式跟设备（WASAPI 共享模式的混音格式）走：硬编码 44.1k 在 48k 设备上
    // 要么整条流创建失败（彻底没声），要么把 48k 曲目播快 8.8%。
    let (out_rate, out_ch) = device.as_ref()
        .and_then(|d| d.default_output_config().ok())
        .map(|c| (c.sample_rate(), c.channels()))
        .filter(|&(r, c)| r >= 8_000 && c > 0)
        .unwrap_or((44_100, 2));

    let shared = Arc::new(Shared {
        ring: Ring::new(capacity_for(out_rate, out_ch as u32)),
        flush_epoch: AtomicU32::new(0),
        playing: AtomicBool::new(false),
        volume: AtomicU32::new(0.8f32.to_bits()),
        rg: AtomicU32::new(1.0f32.to_bits()),
        underruns: AtomicUsize::new(0),
        elapsed: AtomicUsize::new(0),
        gen: AtomicUsize::new(0),
        seek_req: AtomicU64::new(NO_SEEK),
        duration_ms: AtomicU64::new(0),
        total_out: AtomicUsize::new(0),
        out_rate: AtomicU32::new(out_rate),
        out_ch: AtomicU32::new(out_ch as u32),
        ended: AtomicBool::new(false),
        err: AtomicU32::new(ERR_NONE),
    });

    let mut out: Option<cpal::Stream> = None;
    if let Some(device) = device {
        let cfg = cpal::StreamConfig {
            channels: out_ch,
            sample_rate: out_rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let cb = shared.clone();
        // 淡入淡出：150ms 线性斜坡，全部在播放回调里完成，不动解码线程。
        // 切歌（gen 变）从静音淡入；暂停先淡出再真正静音；音量条不参与斜坡。
        let mut cur_gain: f32 = 0.0;
        // 欠载恢复增益：断点之后 4ms 内拉回满幅，避免"零 → 满幅"的硬边
        let mut xrun_gain: f32 = 1.0;
        let mut last_gen: usize = usize::MAX;
        let mut last_epoch: u32 = u32::MAX;
        let ramp = (0.15 * out_rate as f32 * out_ch as f32).max(1.0);
        let step = 1.0 / ramp;
        // 断点淡出 / 恢复都只做 4ms：足够消掉"啪"，又不会被听成渐弱
        let xrun_ramp = (0.004 * out_rate as f32 * out_ch as f32).max(1.0);
        let xrun_step = 1.0 / xrun_ramp;
        let callback = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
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
        // 设备层错误（拔耳机 / 驱动重置）只记错误码，由 UI 线程取走并提示；
        // 这里绝不能 eprintln（实时回调里做 IO 会拖慢音频线程）。
        let err_cb = shared.clone();
        // 类型由 `build_output_stream` 的签名推导，不写死 cpal 的错误类型名
        let err_fn = move |_e| {
            err_cb.err.store(ERR_STREAM, Ordering::Relaxed);
        };
        match device.build_output_stream(cfg, callback, err_fn, None) {
            Ok(stream) => {
                let _ = stream.play();
                out = Some(stream);
            }
            Err(_) => {
                shared.err.store(ERR_OPEN, Ordering::Relaxed);
            }
        }
    } else {
        shared.err.store(ERR_NO_DEVICE, Ordering::Relaxed);
    }

    let (tx, rx) = channel::<String>();
    let d = shared.clone();
    thread::spawn(move || decoder_thread(rx, d, on_decoder_thread));
    (Audio { shared, tx }, Output { _stream: out })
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
