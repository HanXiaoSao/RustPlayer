//! 统一的动效时钟。
//!
//! 之前每个动画各写各的（有的每帧追 45%、有的追 32%），结果"有的快有的慢"，
//! 手感对不上。现在统一成三件事：
//!
//! 1. **时长分级**（下面的 `D_*`）：交互反馈最快、浮层次之、页面切换最慢。
//! 2. **同一条曲线** `ease_out`（快进慢停，近似 `cubic-bezier(.22,1,.36,1)`）。
//! 3. **时间驱动**：`progress(start, now, dur)` 按"已过毫秒 / 总时长"算进度，
//!    不受帧率影响 —— 60Hz 和 144Hz 屏幕上动画时长一致。
//!
//! 约定：动画进度由 `State::step_anim` 推进（绘制函数不许改状态，§7.2），
//! 有动画在跑时 `step_anim` 返回 true，ticker 就会继续唤醒。
use std::time::{SystemTime, UNIX_EPOCH};

/// 交互反馈（按下 / 悬停 / 勾选）
pub(crate) const D_TAP: u32 = 140;
/// 浮层进入（菜单、弹窗）
pub(crate) const D_POP: u32 = 200;
/// 页面切换
pub(crate) const D_PAGE: u32 = 200;
/// 滑块 / 滚动
pub(crate) const D_SLIDE: u32 = 220;
/// 动画帧间隔：60Hz。ticker 在动画期间按这个节奏唤醒。
pub(crate) const D_FRAME: u32 = 16;

/// 单调时钟（毫秒）。只用差值，不关心绝对时间。
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 快进慢停。p ∈ [0,1] → 0..1
pub(crate) fn ease_out(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    1.0 - (1.0 - p) * (1.0 - p) * (1.0 - p)
}

/// 从 `start` 起、经过 `dur` 毫秒后的**已缓动**进度。
pub(crate) fn progress(start: u64, now: u64, dur: u32) -> f32 {
    if dur == 0 {
        return 1.0;
    }
    let t = now.saturating_sub(start);
    if t >= dur as u64 {
        return 1.0;
    }
    ease_out(t as f32 / dur as f32)
}

/// 未缓动的原始进度（0..1），用来判断"动画是否还在跑"。
pub(crate) fn raw_progress(start: u64, now: u64, dur: u32) -> f32 {
    if dur == 0 {
        return 1.0;
    }
    let t = now.saturating_sub(start);
    (t as f32 / dur as f32).clamp(0.0, 1.0)
}
