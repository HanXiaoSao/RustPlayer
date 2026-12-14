//! 顶栏：返回 / 前进 / 搜索框 / 主题 / 设置 / 窗口三键（设计稿布局）。
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HWND};
use winapi::um::winuser::{GetFocus, IsZoomed};

use crate::layout::{rect_hit, Layout};
use crate::render::gfx::{
    draw_icon, fill_round, label, rounded_path,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawPath,
};
use crate::state::State;
use crate::theme::scale::*;
use crate::theme::{
    c_faint, close_fill, control_fill, g_accent, g_line, g_line2, g_mute, g_panel,
    g_text, ga, search_bg, th,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::Hit;

// 顶栏 7 键：0 返回 / 1 前进 / 2 主题 / 3 设置 / 4 最小化 / 5 最大化 / 6 关闭
fn topbar_btn_id(i: usize) -> u8 {
    match i {
        0 => ids::NAV_BACK,
        1 => ids::NAV_FORWARD,
        2 => ids::THEME,
        3 => ids::SETTINGS_BTN,
        4 => ids::WIN_MIN,
        5 => ids::WIN_MAX,
        _ => ids::WIN_CLOSE,
    }
}

pub(crate) unsafe fn draw_titlebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    // 主区顶栏底 + 底线
    fill_round(g, l.main_x, 0.0, l.main_w, crate::layout::TOPBAR_H, 0.0,
               ga(255, th().bg));
    fill_round(g, l.main_x, crate::layout::TOPBAR_H - 1.0, l.main_w, 1.0, 0.0, g_line());

    let cy = crate::layout::TOPBAR_H * 0.5;

    // 搜索框
    let sb = l.search_box();
    let (sx, sy) = (sb.left as f32, sb.top as f32);
    let (sw, sh) = ((sb.right - sb.left) as f32, (sb.bottom - sb.top) as f32);
    let editing = crate::EDIT_HWND != 0 && GetFocus() == crate::EDIT_HWND as HWND;
    let shot = s.hover_btn == ids::SEARCH_FIELD || crate::EDIT_HOVER;
    let spress = s.pressed_btn == ids::SEARCH_FIELD || crate::EDIT_PRESSED;
    fill_round(g, sx, sy, sw, sh, sh * 0.5, ga(255, search_bg()));
    let mut pen: *mut c_void = std::ptr::null_mut();
    let border = if editing || spress { g_accent() } else { g_line() };
    if GdipCreatePen1(border, 1.0, 2, &mut pen) == 0 && !pen.is_null() {
        let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, sh * 0.5);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }
    draw_icon(g, hdc, Icon::Search, sx + 18.0, cy, 15.0,
              if editing || shot { g_text() } else { g_mute() });
    if !editing && crate::search_edit::edit_is_empty() {
        label(hdc, "搜索歌曲、歌手、专辑或歌单", sx + 34.0, cy, sw - 46.0,
              c_faint(), F_SM, W_REG);
    }

    // 右侧 7 键
    {
        // 设置与窗口三键之间的分隔线
        let a = l.topbar_btn(3);
        let b = l.topbar_btn(4);
        let sx = ((a.right + b.left) as f32) * 0.5;
        fill_round(g, sx - 0.5, cy - 9.0, 1.0, 18.0, 0.0, g_line2());
    }
    for i in 0..7 {
        let b = l.topbar_btn(i);
        let id = topbar_btn_id(i);
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let close = i == 6;
        if i < 2 {
            // 返回 / 前进：圆形描边按钮
            fill_round(g, bx, by, bw, bh, bw * 0.5, g_panel());
            if hot || press {
                fill_round(g, bx, by, bw, bh, bw * 0.5, control_fill(hot, press));
            }
            crate::ui::widgets::stroke_round(g, bx, by, bw, bh, bw * 0.5, g_line2());
        } else if close {
            let fill = close_fill(hot, press);
            if fill != 0 { fill_round(g, bx, by, bw, bh, R_MD, fill); }
        } else if hot || press {
            fill_round(g, bx, by, bw, bh, R_MD, control_fill(hot, press));
        }
        let col = if close && (hot || press) { ga(255, (255, 255, 255)) }
                  else if hot { g_text() } else { g_mute() };
        let (ic, sz) = match i {
            0 => (Icon::ChevronLeft, 16.0),
            1 => (Icon::ChevronRight, 16.0),
            2 => (if crate::theme::is_dark() { Icon::Moon } else { Icon::Sun }, 16.0),
            3 => (Icon::Gear, 16.0),
            4 => (Icon::Minimize, 14.0),
            5 => (if IsZoomed(crate::l_hwnd()) != 0 { Icon::Restore } else { Icon::Maximize }, 14.0),
            _ => (Icon::Close, 14.0),
        };
        draw_icon(g, hdc, ic, bx + bw * 0.5, by + bh * 0.5, sz, col);
    }
}

pub(crate) fn hit(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if y >= crate::layout::TOPBAR_H || x < l.main_x {
        return false;
    }
    for i in 0..7 {
        if rect_hit(&l.topbar_btn(i), x, y) {
            h.btn = topbar_btn_id(i);
            return true;
        }
    }
    if rect_hit(&l.search_box(), x, y) {
        h.btn = ids::SEARCH_FIELD;
        return true;
    }
    // 顶栏空白 = 拖动窗口
    h.btn = ids::CAPTION;
    true
}
