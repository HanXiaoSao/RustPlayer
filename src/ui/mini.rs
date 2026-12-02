//! 迷你模式：主窗口缩成 340×120 的置顶小卡片，只画封面、曲目信息、进度与三个控制键。
//!
//! 不新开窗口 —— 复用主窗口意味着零新增后备缓冲、零跨窗口状态同步，
//! 退出迷你模式就是把窗口尺寸还回去。
use std::sync::atomic::Ordering;

use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::audio::Audio;
use crate::layout::Layout;
use crate::render::gfx::{
    ellipsize, fill_round, glyph_pause, glyph_play, glyph_skip, text,
};
use crate::state::State;
use crate::theme::{c_mute, c_text, control_fill, g_accent, g_bar, g_text, ga, hov, th};
use crate::ui::Hit;

/// 迷你卡片上的四个可点区域（与主界面的 id 段错开）
pub(crate) const BTN_PLAY: u8 = 80;
pub(crate) const BTN_PREV: u8 = 81;
pub(crate) const BTN_NEXT: u8 = 82;
pub(crate) const BTN_RESTORE: u8 = 83;

/// 卡片布局常量：所有几何都从这里派生，绘制与命中不会跑偏
const PAD: f32 = 12.0;
const COVER: f32 = 72.0;
const TEXT_X: f32 = 96.0;
const KEY: f32 = 26.0;

fn keys(l: &Layout) -> [(u8, f32, f32); 3] {
    let cy = 88.0;
    // 三个键横向排开：上一首 / 播放暂停 / 下一首
    [
        (BTN_PREV, TEXT_X + KEY * 0.5, cy),
        (BTN_PLAY, TEXT_X + KEY * 1.5 + 8.0, cy),
        (BTN_NEXT, TEXT_X + KEY * 2.5 + 16.0, cy),
    ]
    .map(|(id, cx, y)| (id, cx.min(l.w - PAD - KEY * 0.5), y))
}

fn restore_btn(l: &Layout) -> (f32, f32) {
    (l.w - 22.0, 18.0)
}

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    fill_round(g, 0.0, 0.0, l.w, l.h, 0.0, g_bar());

    // 封面
    let cover = s.album_of_current().and_then(|ai| s.covers.get(&ai));
    if let Some(c) = cover {
        c.paint(g, PAD, PAD, COVER, 8.0);
    } else {
        fill_round(g, PAD, PAD, COVER, COVER, 8.0, hov(14));
    }

    // 曲目信息
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let avail = (l.w - TEXT_X - PAD - 24.0) as i32;
            let title = ellipsize(hdc, &t.title, 13, 600, avail.max(40));
            text(hdc, &title, TEXT_X as i32, 16, c_text(), 13, 600);
            let artist = if t.artist.is_empty() { "未知艺术家" } else { t.artist.as_str() };
            let artist = ellipsize(hdc, artist, 11, 400, avail.max(40));
            text(hdc, &artist, TEXT_X as i32, 37, c_mute(), 11, 400);
        }
    } else {
        text(hdc, "没有正在播放的曲目", TEXT_X as i32, 20, c_mute(), 11, 400);
    }

    // 进度：与底栏同一口径，拖动预览也走同一份状态
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        _ => (s.shown_elapsed_ms(a.shared.elapsed_ms()) / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let pw = (l.w - TEXT_X - PAD - 24.0).max(40.0);
    fill_round(g, TEXT_X, 60.0, pw, 3.0, 1.5, hov(40));
    if pct > 0.0 {
        fill_round(g, TEXT_X, 60.0, pw * pct, 3.0, 1.5, g_accent());
    }

    // 传输键：只有三个，和主界面的播放组同一视觉（实心圆 + 描边箭头）
    let playing = a.shared.playing.load(Ordering::Relaxed);
    for (id, cx, cy) in keys(l) {
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        if id == BTN_PLAY {
            fill_round(g, cx - KEY * 0.5, cy - KEY * 0.5, KEY, KEY, KEY * 0.5,
                       if press { ga(190, th().accent) } else { g_accent() });
            if playing {
                glyph_pause(g, cx, cy, 13.0, ga(255, th().on_accent));
            } else {
                glyph_play(g, cx + 1.5, cy, 13.0, ga(255, th().on_accent));
            }
        } else {
            let bg = control_fill(hot, press);
            if bg != 0 {
                fill_round(g, cx - KEY * 0.5, cy - KEY * 0.5, KEY, KEY, KEY * 0.5, bg);
            }
            let col = if hot { g_text() } else { ga(200, th().text) };
            if id == BTN_PREV {
                glyph_skip(g, cx, cy, 13.0, -1.0, col);
            } else {
                glyph_skip(g, cx, cy, 13.0, 1.0, col);
            }
        }
    }

    // 还原键：两个错位圆角方框（与最大化/还原一致），表示"回到完整窗口"
    let (rx, ry) = restore_btn(l);
    let rhot = s.hover_btn == BTN_RESTORE;
    let rfill = control_fill(rhot, s.pressed_btn == BTN_RESTORE);
    if rfill != 0 {
        fill_round(g, rx - 10.0, ry - 10.0, 20.0, 20.0, 6.0, rfill);
    }
    let rcol = if rhot { g_text() } else { ga(200, th().text) };
    // 两个错位方框：四条 1.2px 短线拼成，描边粗细与主界面一致
    for (ox, oy, w, h) in [(-4.5f32, -4.5f32, 7.0f32, 7.0f32), (-1.5, -1.5, 7.0, 7.0)] {
        fill_round(g, rx + ox, ry + oy, w, 1.2, 0.6, rcol);
        fill_round(g, rx + ox, ry + oy + h - 1.2, w, 1.2, 0.6, rcol);
        fill_round(g, rx + ox, ry + oy, 1.2, h, 0.6, rcol);
        fill_round(g, rx + ox + w - 1.2, ry + oy, 1.2, h, 0.6, rcol);
    }
}

/// 该点是否落在可点控件上。不需要 `State`，窗口过程靠它决定这块能不能拖动窗口。
pub(crate) fn on_control(l: &Layout, x: f32, y: f32) -> bool {
    let (rx, ry) = restore_btn(l);
    if (x - rx).abs() <= 10.0 && (y - ry).abs() <= 10.0 {
        return true;
    }
    for (_, cx, cy) in keys(l) {
        let r = (KEY * 0.5).max(12.0);
        if (x - cx).abs() <= r && (y - cy).abs() <= r {
            return true;
        }
    }
    false
}

/// 迷你模式的命中：只认四个键，其余区域留给窗口拖拽。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.mini {
        return false;
    }
    let (rx, ry) = restore_btn(l);
    if (x - rx).abs() <= 10.0 && (y - ry).abs() <= 10.0 {
        h.btn = BTN_RESTORE;
        return true;
    }
    for (id, cx, cy) in keys(l) {
        let r = (KEY * 0.5).max(12.0);
        if (x - cx).abs() <= r && (y - cy).abs() <= r {
            h.btn = id;
            return true;
        }
    }
    // 其它区域不消费：保持 h.btn = 0，让窗口过程把它当标题栏拖拽
    false
}
