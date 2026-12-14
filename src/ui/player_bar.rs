//! 播放栏：左（封面 + 曲名/歌手）、中（模式/上一首/播放/下一首 + 进度条）、右（音量 + 队列 + 展开）。
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::audio::Audio;
use crate::layout::Layout;
use crate::render::gfx::{
    draw_icon, fill_round, fill_round_grad, label,
};
use crate::state::{PlayMode, State};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, g_accent, g_accent2, g_dim, g_hover_bg, g_line, g_mute,
    g_on_accent, g_text, g_text2, ga, th,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::Hit;

/// 左区：封面 + 曲名 + 歌手。
unsafe fn draw_bar_art(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let (cx, cy, cs) = l.bar_cover();
    if let Some(alb) = s.album_of_current() {
        if let Some(c) = s.album_key_of_idx(alb).and_then(|key| s.cache.covers.get(&key)) {
            c.paint(g, cx, cy, cs, 8.0);
        } else {
            let (g1, g2) = crate::theme::cover_grad(alb);
            fill_round_grad(g, cx, cy, cs, cs, 8.0, g1, g2);
        }
    } else {
        let (g1, g2) = crate::theme::cover_grad(0);
        fill_round_grad(g, cx, cy, cs, cs, 8.0, g1, g2);
    }

    let tx = l.bar_text_x();
    let tw = (l.bar_text_right() - tx).max(80.0);
    let ty = l.bar_title_y();
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            // 设计稿 `.bar-info b{font-size:13px;font-weight:600}`
            label(hdc, &t.title, tx, ty, tw, c_text(), F_MD, W_SEMI);
            // `.bar-info span{font-size:11px;margin-top:5px}`
            label(hdc, if t.artist.is_empty() { "未知艺术家" } else { &t.artist },
                  tx, l.bar_sub_y(), tw, c_mute(), F_XS, W_REG);
        }
    } else {
        label(hdc, "未在播放", tx, ty, tw, c_text(), F_MD, W_SEMI);
        label(hdc, "从列表中选择一首开始", tx, l.bar_sub_y(), tw, c_mute(), F_XS, W_REG);
    }
}

pub(crate) unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    // 播放栏面板底 + 顶部分割线
    fill_round(g, l.bar_x, l.bar_y, l.bar_w, l.bar_h, 0.0, crate::theme::g_panel());
    fill_round(g, l.bar_x, l.bar_y, l.bar_w, 1.0, 0.0, g_line());

    draw_bar_art(g, hdc, s, l);

    let playing = a.shared.playing.load(Ordering::Relaxed);
    let (pcx, pcy) = l.play_c();
    let (mxc, myc) = l.mode_c();
    let (vcx, _) = l.prev_c();
    let (ncx, _) = l.next_c();

    // 模式单键
    {
        let id = ids::PLAY_MODE;
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot { fill_round(g, mxc - 16.0, myc - 16.0, 32.0, 32.0, R_MD, g_hover_bg()); }
        let on = s.play_mode != PlayMode::Loop;
        // 设计稿 `.ctr .tp{color:var(--t2)}`、`.tp.on{color:var(--accent)}`
        let col = if on { g_accent() } else if hot { g_text() } else { g_text2() };
        let ic = match s.play_mode {
            PlayMode::Shuffle => Icon::Shuffle,
            PlayMode::Single => Icon::RepeatOne,
            PlayMode::Loop => Icon::RepeatAll,
        };
        draw_icon(g, hdc, ic, mxc, myc, 17.0, col);
    }

    // 上一首 / 下一首
    for (x, id, ic) in [(vcx, ids::PREV, Icon::Prev), (ncx, ids::NEXT, Icon::Next)] {
        let hot = s.hover_btn == id;
        if hot { fill_round(g, x - 16.0, pcy - 16.0, 32.0, 32.0, R_MD, g_hover_bg()); }
        // 设计稿 `.ctr .tp{color:var(--t2)}`：上一首/下一首静息用 t2，不是 t3
        draw_icon(g, hdc, ic, x, pcy, 17.0, if hot { g_text() } else { g_text2() });
    }

    // 播放键：46px 渐变实心圆
    let hot = s.hover_btn == ids::PLAY;
    if hot {
        fill_round(g, pcx - 27.0, pcy - 27.0, 54.0, 54.0, 27.0, ga(30, th().accent));
    }
    // 设计稿 `.play{background:linear-gradient(140deg,var(--accent),#9B6BFF)}`：
    // 第二端是固定的紫，不是主题的 accent2（否则青色调下按钮会变青）
    fill_round_grad(g, pcx - 23.0, pcy - 23.0, 46.0, 46.0, 23.0,
                    g_accent(), crate::theme::ga(255, (0x9B, 0x6B, 0xFF)));
    draw_icon(g, hdc, if playing { Icon::Pause } else { Icon::Play },
              pcx + if playing { 0.0 } else { 1.0 }, pcy, 20.0, g_on_accent());

    // 进度条（播放钮下方）
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let live = a.shared.elapsed_ms();
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        Some(p) if s.prog_hold_until > crate::anim::now_ms()
            && total > 0
            && (live as i64 - (p * total as f32 * 1000.0) as i64).abs() > 700 =>
            (p * total as f32) as u32,
        _ => (s.shown_elapsed_ms(live) / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let (px, py, pw, ph) = l.progress();
    let trk = if s.hover_prog || s.prog_drag { 5.0 } else { ph };
    let ty = py + (ph - trk) * 0.5;
    fill_round(g, px, ty, pw, trk, trk * 0.5, ga(38, th().t1));
    if pct > 0.0 {
        let fw = (pw * pct).max(trk);
        fill_round_grad(g, px, ty, fw, trk, trk * 0.5, g_accent(), g_accent2());
        if s.hover_prog || s.prog_drag {
            let cx = px + pw * pct;
            let r = if s.prog_drag { 6.5 } else { 5.5 };
            fill_round(g, cx - r, ty + trk * 0.5 - r, r * 2.0, r * 2.0, r, g_on_accent());
        }
    }
    // 时间码（进度条两端，各占 34 宽：左侧右对齐、右侧左对齐，设计稿 `.pg-line span`）
    let (left_x, right_cx) = l.progress_time_x();
    let fy = ty + trk * 0.5;
    crate::render::gfx::text_right_center_y(hdc, &fmt_time(elapsed), left_x, fy,
                                            c_mute(), F_10, W_REG);
    // 右侧时间：设计稿 span 宽 34、文字左对齐，居中锚点 = 轨道尾 + 12 + 17
    crate::render::gfx::text_center_y(hdc, &fmt_time(total), right_cx, fy,
                                      c_mute(), F_10, W_REG);

    // 右区：音量 + 队列 + 展开
    let muted = a.shared.get_volume() <= 0.001;
    for (cx2, cy2, id, on) in [
        { let (x, y) = l.vol_btn_c(); (x, y, ids::VOL_BTN, false) },
        { let (x, y) = l.list_btn_c(); (x, y, ids::QUEUE_POPUP, s.queue_open) },
        { let (x, y) = l.expand_btn_c(); (x, y, ids::IMM_EXPAND, false) },
    ] {
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot || on { fill_round(g, cx2 - 16.0, cy2 - 16.0, 32.0, 32.0, R_MD, g_hover_bg()); }
        let col = if on { g_accent() } else if hot { g_text() } else if muted { g_dim() } else { g_mute() };
        let ic = match id {
            ids::VOL_BTN => if muted { Icon::Mute } else { Icon::Volume },
            ids::QUEUE_POPUP => Icon::Playlist,
            _ => Icon::Expand,
        };
        draw_icon(g, hdc, ic, cx2, cy2, 18.0, col);
    }
}

fn fmt_time(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// 音量横向轨。
pub(crate) unsafe fn draw_vol_live(g: *mut c_void, s: &State, a: &Audio, l: &Layout) {
    let (tx, ty, tw, tht) = l.volume(true);
    if tw <= 1.0 { return; }
    let vol = a.shared.get_volume().clamp(0.0, 1.0);
    let filled = tw * vol;
    let r = tht * 0.5;
    fill_round(g, tx, ty, tw, tht, r, ga(38, th().t1));
    if filled > 0.0 {
        fill_round(g, tx, ty, filled, tht, r,
                   if s.vol_drag { g_accent() } else { ga(220, th().t1) });
    }
    let kx = tx + filled;
    fill_round(g, kx - 4.5, ty + r - 4.5, 9.0, 9.0, 4.5, g_text());
}

pub(crate) fn hit_artwork(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let (cx, cy, cs) = l.bar_cover();
    if x >= cx && x < cx + cs && y >= cy && y < cy + cs { h.btn = ids::BAR_ART; }
}

pub(crate) fn hit_transport(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    let (tx, ty, tw, th) = l.volume(true);
    if x >= tx - 8.0 && x <= tx + tw + 8.0 && y >= ty - 12.0 && y <= ty + th + 12.0 {
        h.btn = ids::VOL_TRACK;
        return;
    }
    let (sx, sy) = l.vol_btn_c();
    if dist(sx, sy) < 18.0 { h.btn = ids::VOL_BTN; return; }
    let (lx, ly) = l.list_btn_c();
    if dist(lx, ly) < 18.0 { h.btn = ids::QUEUE_POPUP; return; }
    let (ex, ey) = l.expand_btn_c();
    if dist(ex, ey) < 18.0 { h.btn = ids::IMM_EXPAND; return; }
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (mxc, myc) = l.mode_c();
    if dist(pcx, pcy) < 24.0 { h.btn = ids::PLAY; }
    else if dist(vcx, vcy) < 20.0 { h.btn = ids::PREV; }
    else if dist(ncx, ncy) < 20.0 { h.btn = ids::NEXT; }
    else if dist(mxc, myc) < 20.0 { h.btn = ids::PLAY_MODE; }
}
