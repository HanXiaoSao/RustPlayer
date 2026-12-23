//! 音频引擎：cpal 输出 + symphonia 解码 + 无锁环形缓冲（无 UI / 无 GDI）。
//!
//! 四条约定：
//! 1. 输出流的采样率/声道数**跟设备走**（`default_output_config`），不再硬编码 44.1k/2ch；
//! 2. 源采样率与设备一致时**逐样本直通**（不解码后处理，保持无损），不一致时才重采样；
//! 3. 进度以「已输出的交错采样数」计（`elapsed`），UI 一律用 `elapsed_ms()` 换算；
//! 4. 缓冲是 `audio_ring` 的 SPSC 无锁环：回调永不等锁、永不分配，欠载只做短淡出。
//!
//! 子模块：`conv`（格式归一 / 下混 / 重采样）、`decoder`（解码线程）、
//! `output`（cpal 流与实时回调）。本文件只放共享状态与装配。

mod conv;
mod decoder;
mod output;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;

use crate::audio_ring::{capacity_for, Ring};
use cpal::traits::{DeviceTrait, HostTrait};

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
    /// 输出流已死（拔耳机 / 驱动重置）。UI 线程看到就调 `Output::rebuild`。
    pub(crate) stream_dead: AtomicBool,
    /// 切歌淡入淡出时长（毫秒），0 = 关闭
    pub(crate) fade_ms: AtomicU32,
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

    pub(crate) fn set_fade_ms(&self, ms: u32) { self.fade_ms.store(ms.min(2000), Ordering::Relaxed); }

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

/// 投递给解码线程的任务：`gen` 由 UI 侧在切歌那一刻确定，**不能**让解码线程
/// 自己读 `shared.gen`。否则快速连点两首时，先到的那首会读到最新的 gen，
/// 在解码循环里一直判等成立、把整首放完——表现为"按了两次下一首，却先听完中间那首"。
pub(crate) type DecodeTask = (usize, String);

pub(crate) struct Audio { pub(crate) shared: Arc<Shared>, pub(crate) tx: Sender<DecodeTask> }

impl Audio {
    /// 取走最近一次音频错误码（取后清零）。0 = 无错误。
    /// 只允许 UI 线程调用（它决定要不要弹提示）。
    pub(crate) fn take_error(&self) -> u32 {
        self.shared.err.swap(ERR_NONE, Ordering::Relaxed)
    }
}

/// 输出流的持有者：`cpal::Stream` 一旦 Drop 就停止播放。
/// 由 `main` 在整段生命周期内持有，所以既不需要 `Box::leak`，`Audio` 也不必可 Clone。
///
/// 内部可变是因为设备丢失后要就地重建流（拔耳机 / 驱动重置）；
/// 只在 UI 线程访问，因此用 `RefCell` 而不是锁。
pub(crate) struct Output {
    inner: RefCell<OutputInner>,
}

struct OutputInner {
    stream: Option<cpal::Stream>,
    /// (采样率, 声道数)：上一次成功建流用的配置，设备枚举失败时作兜底
    format: Option<(u32, u16)>,
    shared: Arc<Shared>,
}

impl Output {
    /// 输出流是否已经死掉（拔耳机 / 驱动重置）。
    pub(crate) fn is_dead(&self) -> bool {
        self.inner.borrow().shared.stream_dead.load(Ordering::Relaxed)
    }

    /// 就地重建输出流。环、时钟、`gen` 都不动——解码线程还在往里填，
    /// 重建成功后从当前位置继续放，用户最多听到一次极短的断音。
    ///
    /// 每次都重新枚举默认设备：拔掉耳机后插回、或换到另一个输出，
    /// 旧句柄往往已经失效，必须拿新的。采样率/声道跟着新设备走，
    /// 同步更新换算基准（`out_rate/out_ch`），否则进度会算错。
    ///
    /// 返回 true 表示新流已经起来；没有可用设备时保持 false，由调用方下次重试。
    pub(crate) fn rebuild(&self) -> bool {
        self.rebuild_with(None, 0)
    }

    /// 按指定设备名与缓冲大小重建输出流。`device = None` 用系统默认；
    /// `buffer = 0` 用设备默认缓冲。
    pub(crate) fn rebuild_with(&self, device: Option<&str>, buffer: u32) -> bool {
        let mut g = self.inner.borrow_mut();
        // 先把旧流 drop 掉：同一个设备上并存两条流会被 WASAPI 拒绝
        g.stream = None;
        let host = cpal::default_host();
        let found = if let Some(name) = device {
            host.output_devices().ok().and_then(|mut ds| {
                ds.find(|d| d.description().map(|desc| desc.name() == name).unwrap_or(false))
            })
        } else {
            None
        };
        let dev = found.or_else(|| host.default_output_device());
        let Some(dev) = dev else { return false; };
        let (rate, ch) = dev.default_output_config().ok()
            .map(|c| (c.sample_rate(), c.channels()))
            .filter(|&(r, c)| r >= 8_000 && c > 0)
            .unwrap_or_else(|| g.format.unwrap_or((44_100, 2)));
        // 新设备可能换了采样率/声道：换算基准必须同步，否则 `elapsed_ms` 会偏。
        // 环容量保持不变——它只决定缓冲长度，不参与正确性。
        g.shared.out_rate.store(rate, Ordering::Relaxed);
        g.shared.out_ch.store(ch as u32, Ordering::Relaxed);
        g.format = Some((rate, ch));
        g.stream = output::build_output(&dev, &g.shared, rate, ch, buffer);
        let ok = g.stream.is_some();
        if ok { g.shared.stream_dead.store(false, Ordering::Relaxed); }
        ok
    }
}

/// 枚举当前系统的输出设备名（空字符串 = 不可用/无设备）。
pub(crate) fn list_output_devices() -> Vec<String> {
    cpal::default_host().output_devices().ok()
        .map(|ds| ds.filter_map(|d| d.description().ok().map(|desc| desc.name().to_string()))
            .filter(|n| !n.is_empty()).collect())
        .unwrap_or_default()
}

/// `on_decoder_thread` 在解码线程启动时执行一次，用来把它提到
/// `THREAD_PRIORITY_ABOVE_NORMAL` —— 具体平台调用由 `main` 提供，本模块保持零 Win32。
pub(crate) fn start_audio(on_decoder_thread: impl Fn() + Send + 'static, buffer_size: u32) -> (Audio, Output) {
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
        stream_dead: AtomicBool::new(false),
        fade_ms: AtomicU32::new(150),
    });

    let stream = match device.as_ref() {
        Some(d) => output::build_output(d, &shared, out_rate, out_ch, buffer_size),
        None => {
            shared.err.store(ERR_NO_DEVICE, Ordering::Relaxed);
            None
        }
    };

    let (tx, rx) = channel::<DecodeTask>();
    let d = shared.clone();
    thread::spawn(move || decoder::decoder_thread(rx, d, on_decoder_thread));
    (
        Audio { shared: shared.clone(), tx },
        Output {
            inner: RefCell::new(OutputInner {
                stream,
                format: Some((out_rate, out_ch)),
                shared,
            }),
        },
    )
}
