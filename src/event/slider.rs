//! 滑块拖动唯一实现：音量轨、底栏进度条、沉浸页进度条的按下 / 移动 / 松手。
//!
//! 三个滑块共用同一套状态（`State::drag_slider`）、几何（`SliderKind::track`）
//! 与收尾逻辑；各调用点只负责在事件入口问一句「这一下是不是滑块」。
use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;

use winapi::shared::windef::HWND;
use winapi::um::winuser::{InvalidateRect, ReleaseCapture, SetCapture};

use crate::app::now_ms;
use crate::audio::Audio;
use crate::layout::{Layout, LYR_SLOT};
use crate::lyrics::lyric_index;
use crate::slider::SliderKind;
use crate::state::State;
use crate::{refresh_tip, VOL_LAST_MS};

/// 指针下的滑块（已按当前视图过滤：沉浸页只认沉浸页进度，底栏只认底栏控件）。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32) -> Option<SliderKind> {
    SliderKind::ALL.into_iter().find(|k| k.enabled(s) && k.hit(l, x, y))
}

/// 按下：进入拖拽并立即跟到指针位置。
pub(crate) fn on_press(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND,
                       l: &Layout, x: f32, y: f32) -> bool {
    let kind = {
        let s = state.borrow();
        if s.ctx.is_some() { return false; }
        hit(&s, l, x, y)
    };
    let Some(kind) = kind else { return false };

    match kind {
        SliderKind::Volume => {
            let v = {
                let mut s = state.borrow_mut();
                s.drag_slider = Some(kind);
                let v = apply_volume(&mut s, l, x, y);
                unsafe { refresh_tip(ch, &s, l); }
                v
            };
            unsafe { VOL_LAST_MS = now_ms(); }
            audio.shared.set_volume(v);
        }
        SliderKind::Progress | SliderKind::ImmersiveProgress => {
            let mut s = state.borrow_mut();
            s.drag_slider = Some(kind);
            apply_progress(&mut s, kind, l, x);
            unsafe { refresh_tip(ch, &s, l); }
        }
    }
    unsafe {
        SetCapture(ch);
        invalidate(ch, l, kind);
    }
    true
}

/// 拖动中：更新预览 / 音量并节流写回音频。返回 `true` 表示这一下由拖拽消费。
pub(crate) fn on_move(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND,
                      l: &Layout, x: f32, y: f32) -> bool {
    let Some(kind) = state.borrow().drag_slider else { return false };
    match kind {
        SliderKind::Volume => {
            let v = {
                let mut s = state.borrow_mut();
                let v = apply_volume(&mut s, l, x, y);
                unsafe { refresh_tip(ch, &s, l); }
                v
            };
            // 拖拽期间按 30ms 节流写回混音器，UI 每帧都跟手
            let now = now_ms();
            let due = now.saturating_sub(unsafe { VOL_LAST_MS }) >= 30;
            if due {
                unsafe { VOL_LAST_MS = now; }
                audio.shared.set_volume(v);
            }
        }
        SliderKind::Progress | SliderKind::ImmersiveProgress => {
            let mut s = state.borrow_mut();
            apply_progress(&mut s, kind, l, x);
            unsafe { refresh_tip(ch, &s, l); }
        }
    }
    unsafe { invalidate(ch, l, kind); }
    true
}

/// 松手：提交最终值（音量落盘 / 进度 seek）并结束拖拽。返回 `true` 表示已消费。
pub(crate) fn on_release(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND,
                         l: &Layout, x: f32, y: f32) -> bool {
    let Some(kind) = state.borrow().drag_slider else { return false };
    match kind {
        SliderKind::Volume => {
            let v = {
                let mut s = state.borrow_mut();
                let v = apply_volume(&mut s, l, x, y);
                s.drag_slider = None;
                s.cfg.save();
                unsafe { refresh_tip(ch, &s, l); }
                v
            };
            audio.shared.set_volume(v);
        }
        SliderKind::Progress | SliderKind::ImmersiveProgress => {
            let seek_ms = {
                let mut s = state.borrow_mut();
                apply_progress(&mut s, kind, l, x);
                s.drag_slider = None;
                let total = s.current
                    .and_then(|i| s.tracks.get(i))
                    .map(|t| t.duration)
                    .unwrap_or(0);
                let p = s.prog_prev.unwrap_or(0.0);
                // 保留预览值并给一段保护期，避免 seek 落地前回弹
                s.prog_hold_until = crate::anim::now_ms() + 700;
                if kind == SliderKind::ImmersiveProgress {
                    let idx = s.lrc_idx;
                    s.lrc_y = -(idx.max(0) as f32) * LYR_SLOT;
                    s.anim = false;
                }
                unsafe { refresh_tip(ch, &s, l); }
                if total > 0 { Some((p * total as f32) as u64 * 1000) } else { None }
            };
            if let Some(ms) = seek_ms { audio.shared.seek(ms); }
        }
    }
    unsafe {
        ReleaseCapture();
        invalidate(ch, l, kind);
    }
    true
}

fn apply_volume(s: &mut State, l: &Layout, x: f32, y: f32) -> f32 {
    let v = SliderKind::Volume.fraction(l, x);
    s.cfg.volume = v;
    if v > 0.001 { s.vol_before_mute = v; }
    s.tip_x = x;
    s.tip_y = y;
    v
}

/// 进度预览：同时让歌词索引跟着拖到的位置走。
fn apply_progress(s: &mut State, kind: SliderKind, l: &Layout, x: f32) {
    let p = kind.fraction(l, x);
    s.prog_prev = Some(p);
    let total = s.current
        .and_then(|i| s.tracks.get(i))
        .map(|t| t.duration)
        .unwrap_or(0);
    let ms = (p * total as f32) as u64 * 1000;
    s.lrc_idx = lyric_index(&s.lrc, ms);
}

unsafe fn invalidate(ch: HWND, l: &Layout, kind: SliderKind) {
    match kind {
        SliderKind::Volume | SliderKind::Progress => {
            InvalidateRect(ch, &l.bar_panel(), 0);
        }
        SliderKind::ImmersiveProgress => {
            InvalidateRect(ch, ptr::null(), 0);
        }
    }
}
