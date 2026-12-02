//! 底部播放条：封面、曲名、传输控制、进度、音量与缓存。
//!
//! 布局参照 Apple Music 的底部播放条：
//! - 左区：封面 + 曲名 / 歌手 + **融合在文字块里的进度线**（不再横贯整条底栏）
//! - 中区：模式单键 → 上一首 → 播放 → 下一首（窗口水平居中）
//! - 右区：沉浸 / 音量（点了才展开竖向滑轨）/ 队列 / 更多
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::audio::Audio;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{ellipsize, fill_round, glyph_disc, glyph_expand, glyph_list, glyph_loop,
    glyph_pause, glyph_play, glyph_shuffle, glyph_single, glyph_skip, glyph_speaker, icon_slab,
    text_center_y, text_right_center_y};
use crate::state::PlayMode;
use crate::layout::{rect_hit, Layout};
use crate::state::State;
use crate::theme::{argb, c_dim, c_mute, c_text, c_text2, control_fill, g_accent, g_bar, g_dim,
    g_mute, g_text, ga, hov, th};
use crate::ui::Hit;

/// 左区：封面 + 两行文字 + 融合式进度线。
/// 进度放在这里而不是横贯整栏，是因为用户明确说"进度条和封面标题的融合非常好，直接抄"。
unsafe fn draw_bar_art(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let (cx, cy, cs) = l.bar_cover();
    if let Some(alb) = s.album_of_current() {
        if let Some(c) = s.covers.get(&alb) {
            c.paint(g, cx, cy, cs, 10.0);
        } else {
            fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
            glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 12.0, g_mute());
        }
    } else {
        fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
        glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 12.0, g_mute());
    }

    let tx = l.bar_text_x();
    let tw = (l.bar_text_right() - tx).max(60.0) as i32;
    let ty = l.bar_title_y();
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let title = ellipsize(hdc, &t.title, 14, 600, tw);
            text_center_y(hdc, &title, tx, ty, c_text(), 14, 600);
            let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
            // 副行右端要给时长让位（时长 44 + 8 间距），否则长歌手下会撞在一起
            let artist = ellipsize(hdc, &artist, 12, 400, (tw - 52).max(40));
            text_center_y(hdc, &artist, tx, l.bar_sub_y(), c_dim(), 12, 400);
        }
    } else {
        text_center_y(hdc, "未在播放", tx, ty + 9.0, c_mute(), 14, 400);
    }

    // ---- 进度：与文字同一列的极细线，时间右对齐在线上方 ----------
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        _ => (s.shown_elapsed_ms(a.shared.elapsed_ms()) / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let (px, py, pw, ph) = l.progress();
    let fw = (pw * pct).clamp(0.0, pw);
    let hot = s.prog_drag;
    fill_round(g, px, py, pw, ph, ph * 0.5, hov(if hot { 46 } else { 34 }));
    if fw > 0.5 {
        fill_round(g, px, py, fw, ph, ph * 0.5,
                   if hot { g_accent() } else { ga(215, th().accent) });
    }
    // 滑块只在有歌时画，且夹在轨道区间内（0% 时不会左溢、100% 时不会右溢）
    if total > 0 {
        let kx = (px + fw - 4.5).clamp(px - 4.5, px + pw - 4.5);
        fill_round(g, kx, py + ph * 0.5 - 4.5, 9.0, 9.0, 4.5,
                   if hot { g_accent() } else { g_text() });
    }
    // 时长：贴文字块右下，与进度线同一行，不和歌手/标题抢位置
    if total > 0 {
        let label = format!("{}:{:02} / {}:{:02}", elapsed / 60, elapsed % 60, total / 60, total % 60);
        text_right_center_y(hdc, &label, l.bar_text_right(), l.bar_sub_y(), c_dim(), 11, 400);
    }
    let _ = c_text2;
}

fn fmt_ms(sec: u32) -> String {
    format!("{}:{:02}", sec / 60, sec % 60)
}
#[allow(dead_code)]
const _FMT_MS: fn(u32) -> String = fmt_ms;

pub(crate) unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let (bx, by, bw, bh) = (l.bar_x, l.bar_y, l.bar_w, l.bar_h);
    // 药丸外壳：圆角 = 高度一半（Apple Music / Lycia 的悬浮播放条）
    elevate(g, bx, by, bw, bh, bh * 0.5, Level::Raised);
    fill_round(g, bx, by, bw, bh, bh * 0.5, g_bar());

    // ---- 左区：封面 + 文字 + 融合进度 ---------------------------------
    draw_bar_art(g, hdc, s, a, l);

    // ---- 中区：模式单键 / 上一首 / 播放 / 下一首 ------------------------
    let playing = a.shared.playing.load(Ordering::Relaxed);
    let (pcx, pcy) = l.play_c();
    let (mxc, myc) = l.mode_c();
    let (vcx, _) = l.prev_c();
    let (ncx, _) = l.next_c();

    // 模式单键：图标随当前模式变（顺序循环 / 单曲循环 / 随机），亮 accent 表示非默认
    {
        let id = 36u8;
        let hot = s.hover_btn == id;
        let bg = control_fill(hot, s.pressed_btn == id);
        icon_slab(g, mxc, myc, 32.0, 9.0, bg);
        let on = s.play_mode != PlayMode::Loop;
        let icol = if on { g_accent() } else if hot { g_text() } else { g_mute() };
        match s.play_mode {
            PlayMode::Shuffle => glyph_shuffle(g, mxc, myc, 16.0, icol),
            PlayMode::Single => glyph_single(g, mxc, myc, 16.0, icol),
            PlayMode::Loop => glyph_loop(g, mxc, myc, 16.0, icol),
        }
    }

    // 上一首 / 下一首：圆形悬停底 40，图标 19
    for (x, id, dir) in [(vcx, 2u8, -1.0f32), (ncx, 3u8, 1.0)] {
        let hot = s.hover_btn == id;
        let down = s.pressed_btn == id;
        if hot || down {
            fill_round(g, x - 20.0, pcy - 20.0, 40.0, 40.0, 20.0, hov(if down { 26 } else { 16 }));
        }
        glyph_skip(g, x, pcy, 19.0, dir, if hot || down { g_text() } else { g_dim() });
    }

    // 播放键：底栏唯一实心焦点，46px；悬停外扩一圈淡 accent 光环
    if s.hover_btn == 1 && s.pressed_btn != 1 {
        fill_round(g, pcx - 26.0, pcy - 26.0, 52.0, 52.0, 26.0, ga(28, th().accent));
    }
    fill_round(g, pcx - 23.0, pcy - 23.0, 46.0, 46.0, 23.0,
               if s.pressed_btn == 1 { ga(200, th().accent) }
               else if s.hover_btn == 1 { ga(255, th().accent) } else { g_accent() });
    let on_accent = argb(255, 0x19, 0x14, 0x0C);
    if playing {
        glyph_pause(g, pcx, pcy, 19.0, on_accent);
    } else {
        glyph_play(g, pcx + 2.0, pcy, 19.0, on_accent);
    }

    // ---- 右区：沉浸 / 音量 / 队列 / 更多（四键等距 44）------------------
    for (cx2, cy2, id, on) in [
        { let (x, y) = l.immersive_c(); (x, y, 37u8, s.immersive) },
        { let (x, y) = l.vol_btn_c(); (x, y, 48u8, s.vol_open) },
        { let (x, y) = l.list_btn_c(); (x, y, 5u8, s.queue_open) },
        { let (x, y) = l.more_btn_c(); (x, y, 39u8, s.bar_menu) },
    ] {
        let hot = s.hover_btn == id || s.pressed_btn == id;
        let fill = if on { ga(34, th().accent) } else { control_fill(hot, s.pressed_btn == id) };
        icon_slab(g, cx2, cy2, 32.0, 9.0, fill);
        let col = if on { g_accent() } else if hot { g_text() } else { g_mute() };
        match id {
            37 => glyph_expand(g, cx2, cy2, 16.0, col),
            48 => {
                // 音量键：按当前音量画三段喇叭（0 静音只画一个喇叭本体）
                glyph_speaker(g, cx2, cy2, 16.0, col);
            }
            5 => glyph_list(g, cx2, cy2, 16.0, col),
            _ => {
                for d in [-4.5f32, 0.0, 4.5] {
                    fill_round(g, cx2 + d - 1.4, cy2 - 1.4, 2.8, 2.8, 1.4, col);
                }
            }
        }
    }

    // ---- 音量浮层：展开时在音量键正上方画一条竖向细轨 -------------------
    if s.vol_open {
        let pop = l.vol_pop_rect();
        let (x, y) = (pop.left as f32, pop.top as f32);
        let (w, h) = ((pop.right - pop.left) as f32, (pop.bottom - pop.top) as f32);
        elevate(g, x, y, w, h, w * 0.5, Level::Raised);
        fill_round(g, x, y, w, h, w * 0.5, ga(255, th().menu));
    }
}

/// 音量竖向滑轨的滑块：只在浮层展开时画，绘制与命中同源。
pub(crate) unsafe fn draw_vol_live(g: *mut c_void, s: &State, a: &Audio, l: &Layout) {
    if !s.vol_open { return; }
    let (tx, ty, tw, tht) = l.volume(true);
    if tht <= 1.0 { return; }
    let vol = a.shared.get_volume().clamp(0.0, 1.0);
    // 竖向：底 = 0，顶 = 1
    let top = ty;
    let filled = tht * vol;
    fill_round(g, tx, top, tw, tht, tw * 0.5, hov(38));
    fill_round(g, tx, top + (tht - filled), tw, filled, tw * 0.5,
               if s.vol_drag { g_accent() } else { ga(220, th().accent) });
    let ky = top + (tht - filled);
    fill_round(g, tx + tw * 0.5 - 9.0, ky - 9.0, 18.0, 18.0, 9.0,
               if s.vol_drag { g_accent() } else { g_text() });
}

/// 播放进度与时间：融合式进度已经在 `draw_bar_art` 里画完，这里只保留空实现，
/// 让 `render::paint_all` 的调用点不必改结构。
pub(crate) unsafe fn draw_bar_live(_g: *mut c_void, _hdc: HDC, _s: &State, _a: &Audio, _l: &Layout) {}

/// 底栏「更多」菜单：浮在播放条上方，与右键菜单同一套底盘与三档反馈。
pub(crate) unsafe fn draw_bar_menu(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.bar_menu { return; }
    let m = l.bar_menu_rect();
    let (x, y) = (m.left as f32, m.top as f32);
    let (w, h) = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
    elevate(g, x, y, w, h, 10.0, Level::Raised);
    fill_round(g, x, y, w, h, 10.0, ga(255, th().menu));
    let liked = s.current.and_then(|i| s.tracks.get(i))
        .map(|t| s.liked.iter().any(|p| *p == t.path)).unwrap_or(false);
    let items = [if liked { "取消收藏" } else { "收藏" }, "查看专辑", "复制标题"];
    for (i, label) in items.iter().enumerate() {
        let r = l.bar_menu_item(i);
        if s.hover_bar_menu == Some(i) {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 6.0, control_fill(true, false));
        }
        text_center_y(hdc, label, (r.left + 14) as f32,
                      (r.top + r.bottom) as f32 * 0.5, c_text2(), 12, 400);
    }
}

/// 底栏左侧：点封面进沉浸页。
pub(crate) fn hit_artwork(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let (cx, cy, cs) = l.bar_cover();
    if x >= cx && x < cx + cs && y >= cy && y < cy + cs { h.btn = 14; }
}
/// 底栏中部与右区：播放/上一首/下一首/模式/沉浸/音量/队列/更多（覆盖式写入）。
pub(crate) fn hit_transport(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    // 「更多」菜单开着时优先级最高：点项、点外面关闭，都不能漏到传输键上
    if s.bar_menu {
        for i in 0..3 {
            if rect_hit(&l.bar_menu_item(i), x, y) { h.btn = 40 + i as u8; return; }
        }
        if !rect_hit(&l.bar_menu_rect(), x, y) { h.btn = 43; return; }
    }
    // 音量浮层展开时：先把整个浮层接住，避免点到"空白"穿透到底下的行
    if s.vol_open {
        let (tx, ty, tw, th) = l.volume(true);
        if x >= tx - 14.0 && x <= tx + tw + 14.0 && y >= ty - 16.0 && y <= ty + th + 16.0 {
            h.btn = 49;   // 音量滑轨本体（拖拽在 main.rs 里处理）
            return;
        }
    }
    let (mx2, my2) = l.more_btn_c();
    if dist(mx2, my2) < 18.0 { h.btn = 39; return; }
    let (ix, iy) = l.immersive_c();
    if dist(ix, iy) < 18.0 { h.btn = 37; return; }
    let (sx, sy) = l.vol_btn_c();
    if dist(sx, sy) < 18.0 { h.btn = 48; return; }
    let (lx, ly) = l.list_btn_c();
    if dist(lx, ly) < 18.0 { h.btn = 5; return; }
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (mxc, myc) = l.mode_c();
    if dist(pcx, pcy) < 24.0 { h.btn = 1; }
    else if dist(vcx, vcy) < 21.0 { h.btn = 2; }
    else if dist(ncx, ncy) < 21.0 { h.btn = 3; }
    else if dist(mxc, myc) < 20.0 { h.btn = 36; }
}
