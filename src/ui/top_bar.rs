//! 顶栏：Logo、状态、搜索框、主题 / 设置 / 窗口键。
//!
//! 扁平化后这里没有独立底色：与页面同色，靠留白与右侧按钮组建立结构。
//! 高度固定 64；搜索框 400×32 居中；右侧 5 个 32×32 热区、图标 16。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HWND};
use winapi::um::winuser::{IsZoomed, GetFocus};
use crate::render::gfx::{
    draw_icon, fill_round, glyph_disc, label, rounded_path, text_center_y,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawPath,
};
use crate::layout::{Layout, TITLE_H, rect_hit};
use crate::{EDIT_HOVER, EDIT_PRESSED, EDIT_HWND, l_hwnd};
use crate::state::State;
use crate::theme::scale::{F_MD, F_XS, W_MED, W_REG, W_SEMI};
use crate::theme::{
    c_faint, c_mute, c_text, c_text2, close_fill, g_accent, g_dim, g_line, g_mute, g_text,
    ga, g_hover_bg, search_bg, th,
};
use crate::ui::icons;
use crate::ui::ids;
use crate::ui::Hit;

/// 顶栏右侧第 i 个键的 id：0 主题 / 1 设置 / 2 最小化 / 3 最大化 / 4 关闭。
fn btn_id(i: usize) -> u8 {
    match i {
        0 => ids::THEME,
        1 => ids::SETTINGS_BTN,
        2 => ids::WIN_MIN,
        3 => ids::WIN_MAX,
        _ => ids::WIN_CLOSE,
    }
}

pub(crate) unsafe fn draw_titlebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let cy = TITLE_H * 0.5;

    if !s.immersive {
        // Logo：一个 9px 的 accent 圆点 + 14/600 品牌名
        glyph_disc(g, 28.0, cy, 9.0, g_accent());
        text_center_y(hdc, "RustPlayer", 44.0, cy, c_text(), F_MD + 1, W_SEMI);

        // 状态 / 扫描进度：只在搜索框左侧还有空间时显示，避免压住胶囊
        if (l.search_box().left as f32) > 240.0 {
            if let Some(n) = s.notice.as_deref() {
                text_center_y(hdc, n, 156.0, cy, c_text2(), F_XS, W_MED);
            } else if s.scan_running() {
                let (done, total) = s.scan_counts();
                let label = if total == 0 {
                    "扫描中…".to_string()
                } else {
                    format!("扫描中 {done} / {total}")
                };
                text_center_y(hdc, &label, 156.0, cy, c_mute(), F_XS, W_REG);
            }
        }
        if s.scan_running() {
            let w = l.w * s.scan_ratio();
            if w > 0.0 {
                fill_round(g, 0.0, TITLE_H - 2.0, w, 2.0, 1.0, ga(200, th().accent));
            }
        }

        // 搜索框：白底 + 1px 描边（与原生 EDIT 共用 search_bg，避免接缝）
        let sb = l.search_box();
        let (sx, sy) = (sb.left as f32, sb.top as f32);
        let (sw, sh) = ((sb.right - sb.left) as f32, (sb.bottom - sb.top) as f32);
        let editing = unsafe { EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND };
        let shot = s.hover_btn == ids::SEARCH_FIELD || unsafe { EDIT_HOVER };
        let spress = s.pressed_btn == ids::SEARCH_FIELD || unsafe { EDIT_PRESSED };
        fill_round(g, sx, sy, sw, sh, 8.0, ga(255, search_bg()));
        let mut pen: *mut c_void = ptr::null_mut();
        let border = if editing || spress { ga(150, th().accent) } else { g_line() };
        if GdipCreatePen1(border, 1.0, 2, &mut pen) == 0 && !pen.is_null() {
            let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 8.0);
            GdipDrawPath(g, pen, p);
            GdipDeletePath(p);
            GdipDeletePen(pen);
        }
        draw_icon(hdc, icons::SEARCH, sx + 17.0, cy, 14.0,
                  if editing || shot { g_text() } else { g_mute() });
        // 占位提示自绘：跟着主题色走，深色下不会糊成一片
        if !editing && unsafe { crate::search_edit::edit_is_empty() } {
            label(hdc, "搜索歌曲、歌手、专辑", sx + 32.0, cy, sw - 44.0,
                  c_faint(), F_MD, W_REG);
        }
    }

    // 右侧 5 键：沉浸页只保留窗口三键（页面自己有返回/收起）
    let start = if s.immersive { 2 } else { 0 };
    for i in start..5 {
        let b = l.header_btn(i);
        let id = btn_id(i);
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let close = i == 4;
        let fill = if close { close_fill(hot, press) } else if hot || press { g_hover_bg() } else { 0 };
        if fill != 0 { fill_round(g, bx, by, bw, bh, 8.0, fill); }
        let col = if hot && close { ga(255, (255, 255, 255)) }
                  else if hot { g_text() } else { g_dim() };
        let (ch, sz) = match i {
            0 => (if crate::theme::is_dark() { icons::THEME_LIGHT } else { icons::THEME_DARK }, 16.0),
            1 => (icons::SETTINGS, 16.0),
            2 => (icons::MINIMIZE, 12.0),
            3 => (if IsZoomed(l_hwnd()) != 0 { icons::RESTORE } else { icons::MAXIMIZE }, 12.0),
            _ => (icons::CLOSE, 12.0),
        };
        draw_icon(hdc, ch, bx + bw * 0.5, by + bh * 0.5, sz, col);
    }
}

/// 顶栏命中：5 键 → 搜索框 → 其余留给拖动窗口。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // 沉浸页左上角的「返回」落在顶栏里：必须放行给 immersive::hit
    if s.immersive && rect_hit(&l.imm_back_btn(), x, y) {
        return false;
    }
    if y < TITLE_H {
        let start = if s.immersive { 2 } else { 0 };
        for i in start..5 {
            if rect_hit(&l.header_btn(i), x, y) { h.btn = btn_id(i); return true; }
        }
        if !s.immersive && rect_hit(&l.search_box(), x, y) {
            h.btn = ids::SEARCH_FIELD;
            return true;
        }
        h.btn = ids::CAPTION;
        return true;
    }
    false
}
