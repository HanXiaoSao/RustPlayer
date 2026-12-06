//! 歌单：总览页 + 两个通用胶囊/头部辅助。
//!
//! 从 `content.rs` 拆出。`pl_pill` / `pl_head` 也被歌单详情页与添加页复用，
//! 所以对外是 `pub(crate)`，由 `content` 反向导入。
use std::ptr;

use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT};

use crate::layout::Layout;
use crate::render::gfx::{
    clip_end, draw_icon, ellipsize, fill_round,
    rounded_path, label, label_top, text_center_y, text_w,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath,
};
use crate::state::State;
use crate::theme::{c_dim, c_faint, c_mute, c_text, c_text2, control_fill, g_accent, g_dim, g_text, ga, hov, th};
use crate::ui::content::draw_empty_state;
use crate::ui::list::row_backdrop;
use crate::ui::scroll;
use crate::ui::icons;
use crate::ui::ids;

pub(crate) unsafe fn pl_pill(g: *mut c_void, hdc: HDC, r: RECT, label: &str,
                             hot: bool, press: bool, accent: bool) {
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if accent {
        let bg = if press { ga(200, th().text) }
                 else if hot { ga(255, th().text) }
                 else { ga(240, th().text) };
        fill_round(g, x, y, w, h, h * 0.5, bg);
        // 胶囊上的字/图标一律用 on_accent：用 page 在两色主题下能凑巧可读，
        // 但语义错位，主色一换就会看不见。
        let fg = ga(255, th().on_accent);
        if w < 60.0 {
            draw_icon(hdc, crate::ui::icons::PLAY, x + w * 0.5, y + h * 0.5, 13.0, fg);
            return;
        }
        draw_icon(hdc, crate::ui::icons::PLAY, x + 20.0, y + h * 0.5, 11.0, fg);
        let tw = text_w(hdc, label, 11, 600) as f32;
        text_center_y(hdc, label, x + (w - tw) * 0.5 + 8.0, y + h * 0.5,
                      crate::theme::rgb(th().on_accent), 11, 600);
    } else {
        fill_round(g, x, y, w, h, h * 0.5, control_fill(hot, press));
        let tw = text_w(hdc, label, 11, 400) as f32;
        text_center_y(hdc, label, x + (w - tw) * 0.5, y + h * 0.5,
                      if hot { c_text() } else { c_dim() }, 11, 400);
    }
}

/// 歌单详情 / 添加页的头部：可选返回箭头 + 左标题 + 副标题，右端由调用方补按钮。
pub(crate) unsafe fn pl_head(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
                             title: &str, sub: &str, back: bool) {
    let x0 = if back { l.main_x + 46.0 } else { l.main_x + 4.0 };
    if back {
        let bb = l.album_back_btn();
        let hot = s.hover_btn == ids::PL_BACK;
        if hot || s.pressed_btn == ids::PL_BACK {
            fill_round(g, bb.left as f32, bb.top as f32, (bb.right - bb.left) as f32,
                       (bb.bottom - bb.top) as f32, 9.0, control_fill(hot, s.pressed_btn == ids::PL_BACK));
        }
        draw_icon(hdc, icons::CHEVRON_LEFT, bb.left as f32 + 17.0, bb.top as f32 + 18.0, 14.0,
                  if hot { g_text() } else { g_dim() });
    }
    let title_max = ((l.pl_rename_btn().left as f32 - x0 - 16.0).clamp(100.0, 360.0)) as i32;
    if s.renaming.is_some() {
        // 改名：标题让位给真的 EDIT 子窗口，这里只画它的胶囊底
        let b = l.pl_title_box();
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = (320.0, 34.0);
        fill_round(g, bx, by, bw, bh, 17.0, ga(255, crate::theme::search_bg()));
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(g_accent(), 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            let p = rounded_path(bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0, 16.0);
            GdipDrawPath(g, pen, p);
            GdipDeletePath(p);
            GdipDeletePen(pen);
        }
    } else {
        label_top(hdc, title, x0, l.main_y + 6.0, title_max.max(80) as f32, c_text(), 22, 700);
    }
    // 22px 标题从 main_y+6 起、实际占约 30px，副标题放 38 会压到标题下缘（差 2px）。
    // 挪到 46：标题底 36、副标题顶 40，留 4px 呼吸。
    label(hdc, sub, x0, l.main_y + 46.0, title_max.max(100) as f32, c_mute(), 11, 400);
}

/// 歌单总览：一行一个歌单，悬停露删除键，右上是「新建歌单」。
pub(crate) unsafe fn draw_playlists(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    label_top(hdc, "歌单", l.main_x + 4.0, l.main_y + crate::layout::HEAD_TITLE_TOP,
              240.0, c_text(), 22, 700);
    let sub = format!("{} 个歌单", s.cfg.playlists.len());
    text_center_y(hdc, &sub, l.main_x + 4.0,
                  l.main_y + crate::layout::HEAD_ROW_TOP + crate::layout::HEAD_ROW_H * 0.5,
                  c_mute(), 11, 400);

    let b = l.pl_new_btn();
    pl_pill(g, hdc, b, "新建歌单", s.hover_btn == ids::PL_NEW, s.pressed_btn == ids::PL_NEW, true);

    let n = s.cfg.playlists.len();
    if n == 0 {
        draw_empty_state(g, hdc, s, l, "还没有歌单",
                         "点右上角「新建歌单」，再把喜欢的歌加进来", false);
        return;
    }
    let top = l.pl_rows_top();
    let view_h = l.pl_view_h();
    let max_scroll = l.pl_max_scroll(n);
    let sc = s.scroll_list.clamp(0.0, max_scroll);
    let clip = scroll::main_clip(g, hdc, l, top, view_h);
    let mut i = (sc / l.pl_row_h()) as usize;
    while i < n {
        let mut r = l.pl_row(i);
        r.top -= sc as i32;
        r.bottom -= sc as i32;
        if r.top as f32 > top + view_h { break; }
        let hot = s.hover_pl == Some(i);
        row_backdrop(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                     (r.bottom - r.top) as f32, false, false, hot);
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let ix = r.left as f32 + 26.0;
        fill_round(g, ix - 15.0, cy - 15.0, 30.0, 30.0, 9.0, hov(th().chip_a));
        // 歌单图标：三条递减的横线，和「专辑」圆盘区分开
        for k in 0..3 {
            let wdt = 12.0 - k as f32 * 3.0;
            fill_round(g, ix - wdt * 0.5, cy - 5.0 + k as f32 * 4.0, wdt, 1.6, 0.8,
                       if hot { g_text() } else { g_dim() });
        }
        let name = ellipsize(hdc, &s.cfg.playlists[i].name, 13, 600,
                             (r.right - r.left - 150).max(60));
        text_center_y(hdc, &name, r.left as f32 + 52.0, cy,
                      if hot { c_text() } else { c_text2() }, 13, 600);
        let nw = text_w(hdc, &name, 13, 600) as f32;
        text_center_y(hdc, &format!("{} 首", s.cfg.playlists[i].tracks.len()),
                      r.left as f32 + 64.0 + nw, cy, c_faint(), 10, 400);

        if hot {
            let mut d = l.pl_delete_btn(i);
            d.top -= sc as i32;
            d.bottom -= sc as i32;
            let dh = s.hover_btn == ids::PL_DELETE;
            if dh {
                fill_round(g, d.left as f32, d.top as f32, 24.0, 24.0, 7.0,
                           control_fill(true, false));
            }
            let (dcx, dcy) = ((d.left + d.right) as f32 * 0.5, (d.top + d.bottom) as f32 * 0.5);
            let col = if dh { g_text() } else { g_dim() };
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(col, 1.6, 2, &mut pen) == 0 && !pen.is_null() {
                GdipDrawLine(g, pen, dcx - 4.0, dcy - 4.0, dcx + 4.0, dcy + 4.0);
                GdipDrawLine(g, pen, dcx - 4.0, dcy + 4.0, dcx + 4.0, dcy - 4.0);
                GdipDeletePen(pen);
            }
        }
        i += 1;
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, top, view_h, sc, max_scroll, n as f32 * l.pl_row_h(), s.scroll_fade, s.scroll_hover);
}
