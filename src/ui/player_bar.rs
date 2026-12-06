//! 底部播放栏：贴底通栏（80px），顶部 1px 分割线 + 2px 进度线。
//!
//! 扁平化之后不再有悬浮胶囊 / 阴影：
//! - 左：48px 封面 + 曲名 / 歌手 + 时间；
//! - 中：模式 / 上一首 / 黑色播放钮 / 下一首；
//! - 右：沉浸 / 音量 / 队列。
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::audio::Audio;
use crate::layout::Layout;
use crate::render::gfx::{
    draw_icon, fill_round, glyph_disc, icon_slab, label, text_right_center_y,
};
use crate::ui::icons;
use crate::state::{PlayMode, State};
use crate::theme::scale::{F_MD, F_SM, F_XS, W_REG, W_SEMI};
use crate::theme::{
    c_faint, c_mute, c_text, g_accent, g_dim, g_hover_bg, g_line, g_mute, g_text,
    ga, th,
};
use crate::ui::ids;
use crate::ui::Hit;

/// 左区：封面 + 两行文字 + 时间。
unsafe fn draw_bar_art(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let (cx, cy, cs) = l.bar_cover();
    if let Some(alb) = s.album_of_current() {
        if let Some(c) = s.album_key_of_idx(alb).and_then(|key| s.cache.covers.get(&key)) {
            c.paint(g, cx, cy, cs, 6.0);
        } else {
            fill_round(g, cx, cy, cs, cs, 6.0, g_hover_bg());
            glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 11.0, g_mute());
        }
    } else {
        fill_round(g, cx, cy, cs, cs, 6.0, g_hover_bg());
        glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 11.0, g_mute());
    }

    let tx = l.bar_text_x();
    let tw = (l.bar_text_right() - tx).max(60.0) as i32;
    let ty = l.bar_title_y();
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            label(hdc, &t.title, tx, ty, tw as f32, c_text(), F_MD + 1, W_SEMI);
            label(hdc, if t.artist.is_empty() { "未知艺术家" } else { &t.artist },
                  tx, l.bar_sub_y(), (tw - 72) as f32, c_mute(), F_SM, W_REG);
        }
    } else {
        label(hdc, "未在播放", tx, ty, tw as f32, c_mute(), F_MD, W_REG);
    }

}

pub(crate) unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    // 顶部分割线 + 进度线（2px，贴在整条底栏最上沿）
    fill_round(g, 0.0, l.bar_y, l.w, 1.0, 0.0, g_line());
    let (px, py, pw, ph) = l.progress();
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let live = a.shared.elapsed_ms();
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        // 松手后 seek 还没落地：继续显示落点，别先弹回旧位置
        Some(p) if s.prog_hold_until > crate::anim::now_ms()
            && total > 0
            && (live as i64 - (p * total as f32 * 1000.0) as i64).abs() > 700 =>
        {
            (p * total as f32) as u32
        }
        _ => (s.shown_elapsed_ms(live) / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    // 悬浮 / 拖拽时轨道加粗并露出进度点；点击与拖动都只改这一个位置来源
    let hot_prog = s.hover_prog || s.prog_drag;
    let trk = if hot_prog { 5.0 } else { 3.0 };
    let ty = py + (ph - trk) * 0.5;
    fill_round(g, px, ty, pw, trk, trk * 0.5, ga(if hot_prog { 40 } else { 26 }, th().text));
    if pct > 0.0 {
        let fw = (pw * pct).max(trk);
        fill_round(g, px, ty, fw, trk, trk * 0.5, ga(255, th().text));
        if hot_prog {
            let cx = px + pw * pct;
            let r = if s.prog_drag { 6.5 } else { 5.5 };
            fill_round(g, cx - r, ty + trk * 0.5 - r, r * 2.0, r * 2.0, r, ga(255, th().text));
        }
    }
    // 时间贴进度线右端：居中会被 44px 播放钮压住半行字
    if total > 0 {
        let txt = format!("{}:{:02} / {}:{:02}", elapsed / 60, elapsed % 60, total / 60, total % 60);
        text_right_center_y(hdc, &txt, l.w - 24.0, l.bar_y + 13.0, c_faint(), F_XS, W_REG);
    }

    draw_bar_art(g, hdc, s, l);

    let playing = a.shared.playing.load(Ordering::Relaxed);
    let (pcx, pcy) = l.play_c();
    let (mxc, myc) = l.mode_c();
    let (vcx, _) = l.prev_c();
    let (ncx, _) = l.next_c();

    // 模式单键：循环 / 单曲 / 随机，非默认时用主色
    {
        let id = ids::PLAY_MODE;
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot { icon_slab(g, mxc, myc, 32.0, 8.0, g_hover_bg()); }
        let on = s.play_mode != PlayMode::Loop;
        let col = if on { g_accent() } else if hot { g_text() } else { g_mute() };
        let ch = match s.play_mode {
            PlayMode::Shuffle => icons::SHUFFLE,
            PlayMode::Single => icons::REPEAT_ONE,
            PlayMode::Loop => icons::REPEAT_ALL,
        };
        draw_icon(hdc, ch, mxc, myc, 15.0, col);
    }

    // 上一首 / 下一首
    for (x, id, ch) in [(vcx, ids::PREV, icons::PREV), (ncx, ids::NEXT, icons::NEXT)] {
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot { icon_slab(g, x, pcy, 36.0, 8.0, g_hover_bg()); }
        draw_icon(hdc, ch, x, pcy, 18.0, if hot { g_text() } else { g_dim() });
    }

    // 播放键：44px 实心圆，填充跟随主题主色（与「播放全部」同一套语言）
    let hot = s.hover_btn == ids::PLAY || s.pressed_btn == ids::PLAY;
    if hot { fill_round(g, pcx - 27.0, pcy - 27.0, 54.0, 54.0, 27.0, ga(30, th().accent)); }
    fill_round(g, pcx - 22.0, pcy - 22.0, 44.0, 44.0, 22.0,
               ga(if s.pressed_btn == ids::PLAY { 214 } else { 255 }, th().accent));
    let fg = ga(255, th().on_accent);
    draw_icon(hdc, if playing { icons::PAUSE } else { icons::PLAY },
              pcx + if playing { 0.0 } else { 1.0 }, pcy, 18.0, fg);

    // 右区：音量 / 队列。沉浸页由点左侧封面进入（底栏不再单占一键）
    for (cx2, cy2, id, on) in [
        { let (x, y) = l.vol_btn_c(); (x, y, ids::VOL_BTN, s.vol_open) },
        { let (x, y) = l.list_btn_c(); (x, y, ids::QUEUE_POPUP, s.queue_open) },
    ] {
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot || on { icon_slab(g, cx2, cy2, 32.0, 8.0, g_hover_bg()); }
        let col = if on { g_accent() } else if hot { g_text() } else { g_mute() };
        let ch = match id {
            ids::VOL_BTN => {
                if a.shared.get_volume() <= 0.001 { icons::MUTE } else { icons::VOLUME }
            }
            _ => icons::PLAYLIST,
        };
        draw_icon(hdc, ch, cx2, cy2, 16.0, col);
    }

    // 音量浮层：展开时在音量键上方画竖向细轨（弹层底色）
    if s.vol_open {
        let pop = l.vol_pop_rect();
        let (x, y) = (pop.left as f32, pop.top as f32);
        let (w, h) = ((pop.right - pop.left) as f32, (pop.bottom - pop.top) as f32);
        fill_round(g, x, y, w, h, w * 0.5, ga(255, th().menu));
    }
}

/// 音量竖向滑轨的滑块：只在浮层展开时画，绘制与命中同源。
pub(crate) unsafe fn draw_vol_live(g: *mut c_void, s: &State, a: &Audio, l: &Layout) {
    if !s.vol_open { return; }
    let (tx, ty, tw, tht) = l.volume(true);
    if tht <= 1.0 { return; }
    let vol = a.shared.get_volume().clamp(0.0, 1.0);
    let filled = tht * vol;
    fill_round(g, tx, ty, tw, tht, tw * 0.5, ga(26, th().text));
    fill_round(g, tx, ty + (tht - filled), tw, filled, tw * 0.5,
               if s.vol_drag { g_accent() } else { ga(200, th().text) });
    let ky = ty + (tht - filled);
    fill_round(g, tx + tw * 0.5 - 8.0, ky - 8.0, 16.0, 16.0, 8.0,
               if s.vol_drag { g_accent() } else { g_text() });
}

/// 底栏左侧：点封面进沉浸页。
pub(crate) fn hit_artwork(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let (cx, cy, cs) = l.bar_cover();
    if x >= cx && x < cx + cs && y >= cy && y < cy + cs { h.btn = ids::BAR_ART; }
}
/// 底栏中部与右区：播放/上一首/下一首/模式/沉浸/音量/队列（覆盖式写入）。
pub(crate) fn hit_transport(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    if s.vol_open {
        let (tx, ty, tw, th) = l.volume(true);
        if x >= tx - 14.0 && x <= tx + tw + 14.0 && y >= ty - 16.0 && y <= ty + th + 16.0 {
            h.btn = ids::VOL_TRACK;
            return;
        }
    }
    let (sx, sy) = l.vol_btn_c();
    if dist(sx, sy) < 18.0 { h.btn = ids::VOL_BTN; return; }
    let (lx, ly) = l.list_btn_c();
    if dist(lx, ly) < 18.0 { h.btn = ids::QUEUE_POPUP; return; }
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (mxc, myc) = l.mode_c();
    if dist(pcx, pcy) < 24.0 { h.btn = ids::PLAY; }
    else if dist(vcx, vcy) < 20.0 { h.btn = ids::PREV; }
    else if dist(ncx, ncy) < 20.0 { h.btn = ids::NEXT; }
    else if dist(mxc, myc) < 20.0 { h.btn = ids::PLAY_MODE; }
}
