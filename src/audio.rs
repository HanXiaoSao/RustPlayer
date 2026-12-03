//! 音频引擎：cpal 输出 + symphonia 解码 + 环形缓冲（无 UI / 无 GDI）。
//!
//! 三条约定：
//! 1. 输出流的采样率/声道数**跟设备走**（`default_output_config`），不再硬编码 44.1k/2ch；
//! 2. 源采样率与设备一致时**逐样本直通**（不解码后处理，保持无损），不一致时才重采样；
//! 3. 进度以「已输出的交错采样数」计（`elapsed`），UI 一律用 `elapsed_ms()` 换算。
use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// `seek_req` 的哨兵值：没有待执行的跳转。
const NO_SEEK: u64 = u64::MAX;

// ---------------------------------------------------------------------------
// Audio: bounded ring, generation-tagged so switches abort stale decodes
// ---------------------------------------------------------------------------
pub(crate) struct Ring { pub(crate) data: Vec<f32>, pub(crate) head: usize, pub(crate) len: usize }

impl Ring {
    pub(crate) fn new(cap: usize) -> Self { Self { data: vec![0.0; cap], head: 0, len: 0 } }
    pub(crate) fn clear(&mut self) { self.head = 0; self.len = 0; }

    /// 写入一段交错采样，返回实际写入数量（0 = 已满）。
    pub(crate) fn push_slice(&mut self, s: &[f32]) -> usize {
        let cap = self.data.len();
        if cap == 0 { return 0; }
        let n = s.len().min(cap - self.len);
        if n == 0 { return 0; }
        let tail = (self.head + self.len) % cap;
        let first = (cap - tail).min(n);
        self.data[tail..tail + first].copy_from_slice(&s[..first]);
        if n > first {
            self.data[..n - first].copy_from_slice(&s[first..n]);
        }
        self.len += n;
        n
    }

    /// 取出一段交错采样，返回实际取出数量（0 = 空）。
    pub(crate) fn pop_into(&mut self, out: &mut [f32]) -> usize {
        let cap = self.data.len();
        if cap == 0 { return 0; }
        let n = out.len().min(self.len);
        if n == 0 { return 0; }
        let first = (cap - self.head).min(n);
        out[..first].copy_from_slice(&self.data[self.head..self.head + first]);
        if n > first {
            out[first..n].copy_from_slice(&self.data[..n - first]);
        }
        self.head = (self.head + n) % cap;
        self.len -= n;
        n
    }
}

/// 音频层错误码：由 cpal 回调 / 初始化 / 解码线程写入，UI 线程读走后清零。
pub(crate) const ERR_NONE: u32 = 0;
pub(crate) const ERR_NO_DEVICE: u32 = 1;
pub(crate) const ERR_OPEN: u32 = 2;
pub(crate) const ERR_STREAM: u32 = 3;
pub(crate) const ERR_DECODE: u32 = 4;

pub(crate) struct Shared {
    pub(crate) ring: Mutex<Ring>,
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
    /// 解码侧写入；缓冲满时**不持锁**、只短暂睡眠退让，换曲（gen 变）时立刻返回 false。
    ///
    /// 锁只在 `copy_from_slice` 期间持有（微秒级）；等空间时锁是放开的，
    /// 所以播放回调的 `try_lock` 不会因为解码线程在等而失败。
    pub(crate) fn push_slice(&self, mut s: &[f32], gen: usize) -> bool {
        if s.is_empty() { return true; }
        loop {
            if self.gen.load(Ordering::Relaxed) != gen { return false; }
            let n = {
                let mut ring = match self.ring.lock() {
                    Ok(r) => r,
                    Err(e) => e.into_inner(),
                };
                let n = ring.push_slice(s);
                self.total_out.fetch_add(n, Ordering::Relaxed);
                n
            };
            s = &s[n..];
            if s.is_empty() { break; }
            // 缓冲满：让出 CPU 等回调腾位置。这里不 notify（回调不再持有 Condvar）
            thread::sleep(std::time::Duration::from_millis(2));
        }
        true
    }

    /// 丢弃未播样本（切歌 / seek）。只有非实时线程调用，允许短暂等锁。
    pub(crate) fn clear_ring(&self) {
        match self.ring.lock() {
            Ok(mut r) => r.clear(),
            Err(e) => e.into_inner().clear(),
        }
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
        if k == 0 { 0 } else { n * 1000 / k }
    }

    /// 换曲时把时钟与曲目信息清零；解码线程和 `play_at` 都会调。
    pub(crate) fn reset_for_track(&self) {
        self.clear_ring();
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
        self.clear_ring();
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
    step: f64,
    pos: f64,
    base: usize,
    hist: Vec<f32>,
}

impl Conv {
    fn new(src_ch: usize, src_rate: u32, ch: usize, rate: u32) -> Self {
        Self {
            passthrough: src_ch == ch && src_rate == rate,
            ch,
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
        let src_ch = src_ch.max(1);
        let frames = src.len() / src_ch;
        for i in 0..frames {
            for c in 0..self.ch {
                let v = if self.ch == 1 {
                    if src_ch == 1 {
                        src[i]
                    } else {
                        let mut sum = 0.0;
                        for k in 0..src_ch { sum += src[i * src_ch + k]; }
                        sum / src_ch as f32
                    }
                } else if src_ch == 1 {
                    src[i]
                } else {
                    src[i * src_ch + c.min(src_ch - 1)]
                };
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
pub(crate) fn decoder_thread(rx: Receiver<String>, shared: Arc<Shared>) {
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
        let mut conv = Conv::new(src_ch, src_rate, out_ch, out_rate);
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
                    let _ = decoder.reset();
                    conv.reset();
                    shared.clear_ring();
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
            match decoded {
                AudioBufferRef::S32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    pcm.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { pcm.push(planes[c][i] as f32 / 2_147_483_648.0); }
                    }
                }
                AudioBufferRef::S16(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    pcm.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { pcm.push(planes[c][i] as f32 / 32_768.0); }
                    }
                }
                AudioBufferRef::F32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    pcm.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { pcm.push(planes[c][i]); }
                    }
                }
                _ => continue,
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

pub(crate) fn start_audio() -> (Audio, Output) {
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
        ring: Mutex::new(Ring::new(32_768)),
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
        // 淡入淡出：200ms 线性斜坡，全部在播放回调里完成，不动解码线程。
        // 切歌（gen 变）从头淡入；暂停先淡出再真正静音；音量条不参与斜坡。
        let mut cur_gain: f32 = 0.0;
        let mut last_gen: usize = usize::MAX;
        // 每「采样」走多少增益；总样本数 = 150ms × 采样率 × 声道。
        // 环形缓冲 32768 交错样本（48k 立体声 ≈ 340ms），淡出留足余量。
        let ramp = (0.15 * out_rate as f32 * out_ch as f32).max(1.0);
        let step = 1.0 / ramp;
        let callback = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let vol = cb.get_volume();
            let rg = cb.get_rg();
            let playing = cb.playing.load(Ordering::Relaxed);
            let g = cb.gen.load(Ordering::Relaxed);
            if g != last_gen {
                // 换曲：从静音开始，避免硬切时的爆音
                last_gen = g;
                cur_gain = 0.0;
            }
            let target = if playing { 1.0 } else { 0.0 };
            // 暂停时还要继续取 200ms 数据做淡出，否则"啪"一下就断
            let drain = cur_gain > 0.0001;
            let mut got = 0usize;
            if playing || drain {
                // 实时安全：这里**绝不等待**。锁被解码线程短暂占用（正在拷样本）
                // 就把这一整块填静音并计入 underrun，音频线程永不被挂起。
                if let Ok(mut ring) = cb.ring.try_lock() {
                    got = ring.pop_into(data);
                }
            }
            for v in data[..got].iter_mut() {
                if cur_gain < target { cur_gain = (cur_gain + step).min(target); }
                else if cur_gain > target { cur_gain = (cur_gain - step).max(target); }
                *v *= vol * cur_gain * rg;
            }
            for v in data[got..].iter_mut() { *v = 0.0; }
            // 没数据可放时直接归零：否则 drain 永远为真，每帧白锁一次 ring
            if !playing && got == 0 { cur_gain = 0.0; }
            if got > 0 {
                cb.elapsed.fetch_add(got, Ordering::Relaxed);
            } else if playing && !cb.ended.load(Ordering::Relaxed) {
                cb.underruns.fetch_add(1, Ordering::Relaxed);
            }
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
    thread::spawn(move || decoder_thread(rx, d));
    (Audio { shared, tx }, Output { _stream: out })
}
