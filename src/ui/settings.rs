//! 设置页：曲库文件夹管理（添加 / 重新扫描 / 移除）。
//!
//! 从 `content.rs` 拆出。这一页与列表/宫格的行模型完全无关，
//! 只有三块：主操作按钮、可滚动的文件夹列表、底部统计。
use std::ptr;

use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::gfx::{
    clip_begin, clip_end, ellipsize, fill_round, rounded_path,
    text, text_center_y, text_right, GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath,
};
use crate::state::{State, View};
use crate::theme::{c_faint, c_mute, c_text, c_text2, g_accent, g_dim, g_mute, g_text, ga, hov, th};
use crate::ui::Hit;

pub(crate) unsafe fn draw_settings(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    text(hdc, "设置", (l.main_x + 4.0) as i32, (l.main_y + 6.0) as i32, c_text(), 22, 700);
    text(hdc, "音乐库位置  ·  自动扫描本机的 FLAC", (l.main_x + 4.0) as i32,
         (l.main_y + 42.0) as i32, c_mute(), 11, 400);

    // ---- 二级标题：扫描音乐 -------------------------------------------
    text(hdc, "扫描音乐", (l.main_x + 4.0) as i32,
         l.settings_scan_head_y() as i32, c_text2(), 12, 700);

    // primary: add a folder
    let b = l.settings_add_btn();
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    let hot = s.hover_btn == 20;
    let press = s.pressed_btn == 20;
    fill_round(g, b.left as f32, b.top as f32, bw, bh, bh * 0.5,
               if press { ga(190, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(236, th().accent) });
    let (pcx, pcy) = (b.left as f32 + 24.0, b.top as f32 + bh * 0.5);
    fill_round(g, pcx - 5.0, pcy - 1.0, 10.0, 2.0, 1.0, ga(255, th().on_accent));
    fill_round(g, pcx - 1.0, pcy - 5.0, 2.0, 10.0, 1.0, ga(255, th().on_accent));
    text(hdc, "添加音乐文件夹", b.left + 38, (b.top as f32 + 11.0) as i32,
         ga(255, th().on_accent), 11, 600);

    // secondary: rescan
    let r2 = l.settings_rescan_btn();
    let (rw, rh) = ((r2.right - r2.left) as f32, (r2.bottom - r2.top) as f32);
    let r2hot = s.hover_btn == 22;
    let r2press = s.pressed_btn == 22;
    fill_round(g, r2.left as f32, r2.top as f32, rw, rh, rh * 0.5,
               if r2press { hov(36) } else if r2hot { hov(26) } else { hov(14) });
    text(hdc, "重新扫描", r2.left + 20, (r2.top as f32 + 11.0) as i32,
         if r2hot { c_text() } else { c_text2() }, 11, 600);

    text(hdc, "已添加的文件夹", (l.main_x + 4.0) as i32, (l.main_y + 172.0) as i32,
         c_faint(), 10, 600);

    if s.cfg.folders.is_empty() {
        text(hdc, "还没有添加任何文件夹", (l.main_x + 4.0) as i32,
             (l.main_y + 202.0) as i32, c_mute(), 12, 400);
        text(hdc, "添加后立即扫描；文件夹会写进配置，下次启动自动恢复曲库",
             (l.main_x + 4.0) as i32, (l.main_y + 226.0) as i32, c_faint(), 11, 400);
    }

    let n = s.cfg.folders.len();
    let sc = s.scroll_list.clamp(0.0, l.settings_max_scroll(n));
    let (lt, lb) = (l.settings_list_top(), l.settings_list_top() + l.settings_list_h());
    let clip = clip_begin(g, hdc, l.main_x + 4.0, lt, l.main_w - 8.0, lb - lt);
    for i in 0..n {
        let r = l.settings_row(i);
        let top = r.top as f32 - sc;
        let bottom = r.bottom as f32 - sc;
        // 只画视口内的行；超出窗口高度的文件夹靠滚轮（以前 take(8) 之后静默不可达）
        if bottom < lt || top > lb { continue; }
        let (rw2, rh2) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        fill_round(g, r.left as f32, top, rw2, rh2, 10.0, hov(12));

        // folder mark: tab + body
        let fx = r.left as f32 + 20.0;
        let fy = top + rh2 * 0.5;
        fill_round(g, fx - 7.0, fy - 6.0, 5.0, 4.0, 1.5, g_dim());
        fill_round(g, fx - 7.0, fy - 4.0, 14.0, 10.0, 2.0, g_dim());

        let text_w_max = (rw2 - 92.0).max(60.0) as i32;
        let name = ellipsize(hdc, &s.cfg.folders[i], 11, 400, text_w_max);
        text(hdc, &name, r.left + 36, (top + 13.0) as i32, c_text2(), 11, 400);

        // remove
        let xcx = r.right as f32 - 22.0;
        let xcy = top + 21.0;
        let xhot = s.hover_folder == Some(i);
        if xhot {
            fill_round(g, xcx - 12.0, xcy - 12.0, 24.0, 24.0, 6.0, hov(24));
        }
        let xcol = if xhot { g_text() } else { g_mute() };
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(xcol, 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, xcx - 4.0, xcy - 4.0, xcx + 4.0, xcy + 4.0);
            GdipDrawLine(g, pen, xcx + 4.0, xcy - 4.0, xcx - 4.0, xcy + 4.0);
            GdipDeletePen(pen);
        }
    }
    clip_end(g, hdc, clip);

    // ---- 二级标题：播放 -----------------------------------------------
    text(hdc, "播放", (l.main_x + 4.0) as i32,
         l.settings_play_head_y() as i32, c_text2(), 12, 700);
    let tb = l.settings_rg_toggle();
    let ton = s.cfg.replay_gain;
    let thot = s.hover_btn == 66;
    if thot {
        fill_round(g, tb.left as f32, tb.top as f32, (tb.right - tb.left) as f32,
                   (tb.bottom - tb.top) as f32, 8.0, hov(14));
    }
    let (bx, by) = (tb.left as f32 + 12.0, (tb.top + tb.bottom) as f32 * 0.5);
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(if ton { g_accent() } else { g_mute() }, 1.4, 2, &mut pen) == 0
        && !pen.is_null() {
        let p = rounded_path(bx - 7.0, by - 7.0, 14.0, 14.0, 3.0);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }
    if ton {
        let mut p2: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(g_accent(), 1.8, 2, &mut p2) == 0 && !p2.is_null() {
            GdipDrawLine(g, p2, bx - 3.5, by, bx - 0.5, by + 3.5);
            GdipDrawLine(g, p2, bx - 0.5, by + 3.5, bx + 4.5, by - 3.5);
            GdipDeletePen(p2);
        }
    }
    text_center_y(hdc, "音量均衡（ReplayGain）", bx + 16.0, by,
                  if ton { c_text() } else { c_text2() }, 11, 400);
    text(hdc, "按标签把响度压到同一水平；只衰减不放大，不会削波",
         (l.main_x + 4.0) as i32, (tb.bottom as f32 + 4.0) as i32, c_faint(), 10, 400);

    // ---- 二级标题：关闭窗口 -------------------------------------------
    text(hdc, "关闭窗口", (l.main_x + 4.0) as i32,
         l.settings_close_head_y() as i32, c_text2(), 12, 700);
    const CLOSE_OPTS: [&str; 3] = ["每次询问", "最小化到托盘（后台继续播放）", "直接退出"];
    for (i, label) in CLOSE_OPTS.iter().enumerate() {
        let r = l.settings_close_opt(i);
        let active = s.cfg.close_action as usize == i;
        let hot = s.hover_btn == 56 + i as u8;
        if active || hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 8.0,
                       if active { ga(28, th().accent) } else { hov(14) });
        }
        let (dx, dy) = (r.left as f32 + 14.0, (r.top + r.bottom) as f32 * 0.5);
        if active {
            fill_round(g, dx - 4.0, dy - 4.0, 8.0, 8.0, 4.0, g_accent());
        } else {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(g_mute(), 1.3, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(dx - 4.5, dy - 4.5, 9.0, 9.0, 4.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        text_center_y(hdc, label, dx + 14.0, dy,
                      if active { c_text() } else { c_text2() }, 11,
                      if active { 600 } else { 400 });
    }

    // ---- 二级标题：播放统计 -------------------------------------------
    // 只在放得下时画：窗口矮的时候宁可整块不显示，也不要叠到「关闭窗口」上
    let sy = l.main_y + 600.0;
    if sy + 40.0 < l.main_y + l.main_h {
        text(hdc, "播放统计", (l.main_x + 4.0) as i32, sy as i32, c_text2(), 12, 700);
        let top = s.top_played(5);
        if top.is_empty() {
            text(hdc, "还没有播放记录，放几首就会出现在这里",
                 (l.main_x + 4.0) as i32, (sy + 26.0) as i32, c_faint(), 11, 400);
        } else {
            for (i, (title, n)) in top.iter().enumerate() {
                let y = sy + 26.0 + i as f32 * 22.0;
                if y + 16.0 > l.main_y + l.main_h { break; }
                let name = ellipsize(hdc, title, 11, 400, 300);
                text(hdc, &name, (l.main_x + 4.0) as i32, y as i32, c_text2(), 11, 400);
                text_right(hdc, &format!("{} 次", n), (l.main_x + 380.0) as i32,
                           y as i32, c_faint(), 10, 400);
            }
        }
    }

    // footer: what the scan actually found
    let stat = format!("当前曲库：{} 首歌  ·  {} 张专辑", s.tracks.len(), s.albums.len());
    let fy = (l.main_y + l.main_h - 28.0).max(l.main_y + 220.0);
    text(hdc, &stat, (l.main_x + 4.0) as i32, fy as i32, c_faint(), 10, 400);
}

/// 设置页：添加文件夹、重新扫描、移除文件夹。
pub(crate) fn hit_settings(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // the settings page owns the main area: no rows, no cards
    if s.view == View::Settings {
        if rect_hit(&l.settings_add_btn(), x, y) {
            h.btn = 20;
        } else if rect_hit(&l.settings_rescan_btn(), x, y) {
            h.btn = 22;
        }
        if rect_hit(&l.settings_rg_toggle(), x, y) { h.btn = 66; }
        // 关闭行为三选一：btn 56 / 57 / 58
        for i in 0..3 {
            if rect_hit(&l.settings_close_opt(i), x, y) { h.btn = 56 + i as u8; }
        }
        let n = s.cfg.folders.len();
        let sc = s.scroll_list.clamp(0.0, l.settings_max_scroll(n));
        let (lt, lb) = (l.settings_list_top(), l.settings_list_top() + l.settings_list_h());
        if y >= lt && y <= lb {
            for i in 0..n {
                let mut r = l.settings_remove(i);
                r.top -= sc as i32;
                r.bottom -= sc as i32;
                if rect_hit(&r, x, y) { h.folder = Some(i); break; }
            }
        }
        return true;
    }
    false
}
