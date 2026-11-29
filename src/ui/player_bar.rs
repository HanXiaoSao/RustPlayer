//! 底部播放条：封面、曲名、传输控制、进度、音量与缓存。
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::audio::Audio;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{icon_slab, ellipsize, fill_round, glyph_disc, glyph_expand, glyph_list, glyph_mode, glyph_pause, glyph_play, glyph_skip, glyph_speaker, text_center_y, text_right_center_y};
use crate::layout::Layout;
use crate::state::State;
use crate::theme::{argb, c_dim, c_mute, c_text, control_fill, g_accent, g_bar, g_dim, g_mute, g_text, ga, hov, th};
use crate::ui::Hit;


pub(crate) unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let (bx, by, bw, bh) = (l.bar_x, l.bar_y, l.bar_w, l.bar_h);
    // 阴影统一走 elevate：浅色用暖灰低 alpha，深色用纯黑；九宫格按 16px 圆角拉伸
    elevate(g, bx, by, bw, bh, 16.0, Level::Raised);
    fill_round(g, bx, by, bw, bh, 16.0, g_bar());

    // 左区：封面 56 + 曲名/歌手，与控件行同一中线；左安全边距 24
    let cs = 56.0;
    let cx = bx + 24.0;
    let cy = l.bar_ctrl_y() - cs * 0.5;
    if let Some(alb) = s.album_of_current() {
        if let Some(c) = s.covers.get(&alb) {
            c.paint(g, cx, cy, cs, 10.0);
        } else {
            fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
            glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 10.0, g_mute());
        }
    } else {
        fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
    }
    let tx = (cx + cs + 16.0) as i32;
    // 曲目文字右边界止于进度条左端之前，避免和进度/时间重叠
    let tw = ((l.progress().0 - 32.0) as i32 - tx).max(60);
    let mid = l.bar_ctrl_y();                    // 与 56px 封面同一中线
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let title = ellipsize(hdc, &t.title, 13, 600, tw);
            text_center_y(hdc, &title, tx as f32, mid - 10.0, c_text(), 13, 600);
            let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
            let artist = ellipsize(hdc, &artist, 11, 400, tw);
            text_center_y(hdc, &artist, tx as f32, mid + 10.0, c_dim(), 11, 400);
        }
    } else {
        text_center_y(hdc, "未在播放", tx as f32, mid, c_mute(), 13, 400);
    }

    // 中区：一体化传输轨道——模式 / 上一首 / 播放 / 下一首 / 音量
    let playing = a.shared.playing.load(Ordering::Relaxed);
    let (pcx, pcy) = l.play_c();
    let (vcx, _) = l.prev_c();
    let (ncx, _) = l.next_c();

    // 播放模式：单键循环。状态只由图标表达（回环/单曲1/交叉箭头），
    // 底盘走与其它功能键一致的 静息无底 → 悬停淡灰 → 按下深灰；不再常亮 accent。
    {
        let (mx, my) = l.bar_mode_c();
        let hot = s.hover_btn == 36;
        let bg = control_fill(hot, s.pressed_btn == 36);
        icon_slab(g, mx, my, 32.0, 8.0, bg);
        let icol = if hot { g_text() } else { g_mute() };
        glyph_mode(g, mx, my, 16.0, s.play_mode.icon_idx(), icol);
    }

    // 上一首 / 下一首：40px 命中底盘，图标 18
    for (x, id, dir) in [(vcx, 2u8, -1.0f32), (ncx, 3u8, 1.0)] {
        let hot = s.hover_btn == id || s.pressed_btn == id;
        if hot {
            fill_round(g, x - 20.0, pcy - 20.0, 40.0, 40.0, 10.0,
                       hov(if s.pressed_btn == id { 28 } else { 18 }));
        }
        glyph_skip(g, x, pcy, 18.0, dir, if hot { g_text() } else { g_dim() });
    }

    // 播放钮：底栏唯一实心焦点，42px；图标 18 保证在实底上不糊
    if s.hover_btn == 1 && s.pressed_btn != 1 {
        // 悬停光环：比实体大一圈的淡 accent，不改主色就不会"跳"
        fill_round(g, pcx - 24.0, pcy - 24.0, 48.0, 48.0, 24.0, ga(30, th().accent));
    }
    fill_round(g, pcx - 21.0, pcy - 21.0, 42.0, 42.0, 21.0,
               if s.pressed_btn == 1 { ga(200, th().accent) }
               else if s.hover_btn == 1 { ga(255, th().accent) } else { g_accent() });
    let on_accent = argb(255, 0x19, 0x14, 0x0C);
    if playing {
        glyph_pause(g, pcx, pcy, 18.0, on_accent);
    } else {
        glyph_play(g, pcx + 2.0, pcy, 18.0, on_accent);
    }

    // 音量：紧邻播放簇右侧，图标 + 细条，调节手感贴着传输键
    let (vx, vy, vw, vh) = l.volume();
    let (sx, sy) = l.speaker_c();
    glyph_speaker(g, sx, sy, 16.0, g_mute());
    fill_round(g, vx, vy, vw, vh, 1.5, hov(38));

    // 右侧收尾：沉浸页（倒数第二）→ 播放列表（最右）
    let (px, py) = l.immersive_c();
    let pfill = if s.immersive { hov(12) }
                else { control_fill(s.hover_btn == 37, s.pressed_btn == 37) };
    icon_slab(g, px, py, 32.0, 8.0, pfill);
    let pcol = if s.immersive || s.hover_btn == 37 { g_accent() } else { g_mute() };
    glyph_expand(g, px, py, 16.0, pcol);

    let (lx, ly) = l.list_btn_c();
    let lhot = s.hover_btn == 5 || s.pressed_btn == 5;
    let lfill = if s.queue_open { ga(34, th().accent) }
                else { control_fill(s.hover_btn == 5, s.pressed_btn == 5) };
    icon_slab(g, lx, ly, 32.0, 8.0, lfill);
    let lcol = if s.queue_open { g_accent() }
               else if lhot { g_text() } else { g_mute() };
    glyph_list(g, lx, ly, 16.0, lcol);
}

/// The live slice of the bar: progress fill, clock, volume fill.
pub(crate) unsafe fn draw_bar_live(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    // 拖动进度条时只显示预览位置，松手才真的 seek；否则跟实时已播时间走
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        _ => (a.shared.elapsed_ms() / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };

    let (px, py, pw, ph) = l.progress();
    let fw = (pw * pct).max(0.0);
    fill_round(g, px, py, pw, ph, ph * 0.5, hov(38));
    if fw > 1.0 {
        fill_round(g, px, py, fw, ph, ph * 0.5, g_accent());
    }
    // 0 进度也画滑块：空轨道看着像"进度条没显示"
    fill_round(g, px + fw - 5.0, py - 3.0, 10.0, ph + 6.0, 5.0, g_text());
    // Apple Music：时间分列进度条两端，左已播、右总长
    let cur = format!("{}:{:02}", elapsed / 60, elapsed % 60);
    let dur = format!("{}:{:02}", total / 60, total % 60);
    let ty = py + ph * 0.5;
    // 时间与进度条两端等距 12px，比贴着条端更耐看
    text_right_center_y(hdc, &cur, px - 12.0, ty, c_dim(), 10, 400);
    text_center_y(hdc, &dur, px + pw + 12.0, ty, c_dim(), 10, 400);

    let (vx, vy, vw, vh) = l.volume();
    let vol = a.shared.get_volume();
    if vw > 8.0 {
        fill_round(g, vx, vy, (vw * vol).max(0.0), vh, 1.5, g_dim());
        fill_round(g, vx + vw * vol - 5.0, vy - 3.5, 10.0, vh + 7.0, 5.0, g_text());
    }

}

/// 底栏左侧：点封面进沉浸页、点纯净接沉浸歌词页。
pub(crate) fn hit_artwork(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    // click the bar artwork to open the immersive page
    {
        let cs = 56.0;
        let (cx, cy) = (l.bar_x + 24.0, l.bar_ctrl_y() - cs * 0.5);
        if x >= cx && x < cx + cs && y >= cy && y < cy + cs { h.btn = 14; }
    }
    // 沉浸页按钮：对角展开
    {
        let (px, py) = l.immersive_c();
        // 18 = 36px 命中：比 32px 底盘大一圈，又与左侧音量、右侧列表（44 间距）不相撞
        if ((x - px).powi(2) + (y - py).powi(2)).sqrt() < 18.0 {
            h.btn = 37;
        }
    }
}
/// 底栏中部：播放/上一首/下一首/列表按钮（覆盖式写入）。
pub(crate) fn hit_transport(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (lx, ly) = l.list_btn_c();
    let (mx, my) = l.bar_mode_c();
    if dist(pcx, pcy) < 23.0 { h.btn = 1; }
    else if dist(vcx, vcy) < 20.0 { h.btn = 2; }
    else if dist(ncx, ncy) < 20.0 { h.btn = 3; }
    else if dist(mx, my) < 20.0 { h.btn = 36; }
    else if dist(lx, ly) < 20.0 { h.btn = 5; }
}

