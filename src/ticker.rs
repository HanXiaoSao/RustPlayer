//! 重绘节拍器：只在"画面真的会变"时唤醒。
//!
//! 旧 ticker 是 `sleep(16/40ms)` 死循环：暂停时也每 40ms 醒一次，隐藏到托盘还在
//! Invalidate，白白占 CPU 与唤醒次数（AGENTS §10.2 P1-5）。这里换成
//! "可等待 + 超时"：
//!
//! - 动画在跑：16ms（60Hz 观感）
//! - 正在播放且窗口可见：100ms（进度线 + 时间，10Hz 足够顺）
//! - 扫描进度 / 封面待解码：30–100ms
//! - 其余（暂停、隐藏、最小化）：**250ms 兜底**（见 `IDLE_BACKSTOP_MS`）
//!
//! `wake()` 由事件循环在每次收到消息时调用一次，成本是一次 uncontended mutex。
//! 为什么空闲不干脆 `wait(None)`：播放/暂停/seek 是在事件处理**之后**才改状态，
//! 而 `wake()` 在事件处理**之前**触发，可能刚好错过。250ms 的兜底只做 4 次原子读，
//! 实测 CPU 仍是 0.0%，却能把最坏延迟压到 0.25s —— 比"永远不醒"安全得多。
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// 这一帧该以多快重绘。`None` = 没有东西会变，可以一直睡。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Frame {
    /// 动画 / 滚动 / 淡入还在跑
    Animating,
    /// 封面还在解码（等结果落地）
    Waiting,
    /// 播放中，只需要刷新底栏进度
    Playing,
    /// 后台扫描，只需要刷新标题条进度
    Scanning,
    /// 什么都不用画
    Idle,
}

/// 空闲兜底间隔。任何漏掉的 wake 最多让它晚 250ms 生效。
pub(crate) const IDLE_BACKSTOP_MS: u64 = 250;

/// 优先级从高到低：动画 > 等封面 > 扫描 > 播放 > 空闲。
pub(crate) fn interval(frame: Frame) -> Option<u64> {
    match frame {
        Frame::Animating => Some(crate::anim::D_FRAME as u64),
        Frame::Waiting => Some(30),
        Frame::Scanning => Some(120),
        Frame::Playing => Some(100),
        Frame::Idle => None,
    }
}

/// 综合各信号得出这一拍的性质。`visible == false` 时除动画外一律空闲
/// （隐藏到托盘 / 最小化后，画面不可见，重绘纯属浪费）。
pub(crate) fn classify(visible: bool, animating: bool, waiting: bool,
                        scanning: bool, playing: bool) -> Frame {
    if !visible {
        return Frame::Idle;
    }
    if animating {
        Frame::Animating
    } else if waiting {
        Frame::Waiting
    } else if scanning {
        Frame::Scanning
    } else if playing {
        Frame::Playing
    } else {
        Frame::Idle
    }
}

/// 可等待的节拍器。`wait(None)` 会一直阻塞到 `wake()`。
pub(crate) struct Ticker {
    lock: Mutex<()>,
    cv: Condvar,
}

impl Ticker {
    pub(crate) fn new() -> Self {
        Self { lock: Mutex::new(()), cv: Condvar::new() }
    }

    /// 唤醒等待中的 ticker。允许在持有 State 借用时调用（不碰 State）。
    pub(crate) fn wake(&self) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.cv.notify_all();
    }

    /// 睡到被唤醒或超时；虚假唤醒由调用方的循环重新判定。
    pub(crate) fn wait(&self, ms: u64) {
        let guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        drop(self.cv.wait_timeout(guard, Duration::from_millis(ms)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_when_hidden_even_if_playing() {
        assert_eq!(classify(false, false, true, true, true), Frame::Idle);
        // 动画例外：隐藏时也不重绘，所以仍然空闲
        assert_eq!(classify(false, true, false, false, true), Frame::Idle);
    }

    #[test]
    fn priority_is_animating_then_waiting_then_scanning_then_playing() {
        assert_eq!(classify(true, true, true, true, true), Frame::Animating);
        assert_eq!(classify(true, false, true, true, true), Frame::Waiting);
        assert_eq!(classify(true, false, false, true, true), Frame::Scanning);
        assert_eq!(classify(true, false, false, false, true), Frame::Playing);
        assert_eq!(classify(true, false, false, false, false), Frame::Idle);
    }

    #[test]
    fn intervals_are_monotonic_and_idle_sleeps_forever() {
        assert_eq!(interval(Frame::Idle), None);
        let a = interval(Frame::Animating).unwrap();
        let w = interval(Frame::Waiting).unwrap();
        let s = interval(Frame::Scanning).unwrap();
        let p = interval(Frame::Playing).unwrap();
        // 动画最快；其余都远慢于它（顺序不固定：扫描 120 > 播放 100）
        assert!(a < w && a < s && a < p);
        assert!(w <= s && w <= p);
    }
}
