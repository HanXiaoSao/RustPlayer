//! 自绘标题条：品牌、搜索框、主题 / 沉浸 / 窗口按钮。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HWND};
use winapi::um::winuser::{IsZoomed, GetFocus};
use crate::render::gfx::{GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, ellipse_path, fill_round, glyph_disc, glyph_search, rounded_path, text_center_y};
use crate::layout::{Layout, TITLE_H, rect_hit};
use crate::{EDIT_HOVER, EDIT_PRESSED, EDIT_HWND, l_hwnd};
use crate::state::State;
use crate::theme::{c_mute, c_text, c_text2, close_fill, control_fill, g_accent, g_dim, g_mute, g_text, ga, hov, is_dark, search_bg, th};
use crate::ui::Hit;

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------
pub(crate) unsafe fn draw_titlebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let cy = TITLE_H * 0.5;
    // 沉浸页是纯内容页：品牌名会正好压在页面自己的「返回」键上，必须让位
    if !s.immersive {
        glyph_disc(g, 26.0, cy, 8.0, g_accent());
        text_center_y(hdc, "RustPlayer", 42.0, cy, c_text(), crate::theme::scale::F_MD, crate::theme::scale::W_SEMI);

        // 状态行：借品牌名右边的空档，不压搜索胶囊（窄窗时整段隐藏）。
        // 错误提示优先于扫描进度 —— 一次性提示更有信息量。
        if (l.search_box().left as f32) > 220.0 {
            if let Some(n) = s.notice.as_deref() {
                text_center_y(hdc, n, 116.0, cy, c_text2(),
                              crate::theme::scale::F_XS, crate::theme::scale::W_MED);
            } else if s.scan_running() {
                let (done, total) = s.scan_counts();
                let label = if total == 0 {
                    "扫描中…".to_string()
                } else {
                    format!("扫描中 {done} / {total}")
                };
                text_center_y(hdc, &label, 116.0, cy, c_mute(),
                              crate::theme::scale::F_XS, crate::theme::scale::W_REG);
            }
        }
        // 标题条下沿 2px 进度线：不占布局、不需要命中区
        if s.scan_running() {
            let w = l.w * s.scan_ratio();
            if w > 0.0 {
                fill_round(g, 0.0, TITLE_H - 2.0, w, 2.0, 1.0, ga(200, th().accent));
            }
        }
    }

    // search field - the strip is the only chrome we own, so it doubles as the
    // command bar. Only the backdrop is drawn here: the text, caret and IME live
    // in the native EDIT child that sits on top.
    if !s.immersive {
        let sb = l.search_box();
        let (sx, sy) = (sb.left as f32, sb.top as f32);
        let (sw, sh) = ((sb.right - sb.left) as f32, (sb.bottom - sb.top) as f32);
        let editing = unsafe { EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND };
        // 指针停在原生 EDIT 上时 canvas 收不到 mousemove，只靠 hover_btn 永远
        // 点不亮；EDIT 子类化里维护的 EDIT_HOVER 才是真实状态
        let shot = s.hover_btn == 26 || unsafe { EDIT_HOVER };
        let spress = s.pressed_btn == 26 || unsafe { EDIT_PRESSED };
        // the fill must stay identical to the EDIT brush or a seam shows where
        // the control sits inside the capsule, so hover is a ring instead
        // Apple 式全圆胶囊：圆角正好是高度的一半
        fill_round(g, sx, sy, sw, sh, sh * 0.5, ga(255, search_bg()));
        if shot && !editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(hov(if spress { 60 } else { 34 }), 1.0, 2, &mut pen) == 0
                && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, sh * 0.5 - 0.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        // Lycia 式「聚焦环」：胶囊外面再套一圈 2px 的淡 accent，
        // 比只换 1px 描边更容易看出"现在打字会进这里"
        if editing || shot {
            let a = if s.pressed_btn == 26 || unsafe { EDIT_PRESSED } { 46 } else if editing { 34 } else { 18 };
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(ga(a, th().accent), 2.0, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(sx - 1.5, sy - 1.5, sw + 3.0, sh + 3.0, (sh + 3.0) * 0.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        if editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(g_accent(), 1.0, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, sh * 0.5 - 0.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        // 放大镜的手柄朝右下，视觉重心比几何中心低，所以往上提 1px 才和占位文字齐
        glyph_search(g, sx + 16.0, sy + sh * 0.5 - 1.0, 5.0,
                     if editing || shot { g_text() } else { g_mute() });
    }

    // 沉浸页有自己的左上返回 / 右下收起，标题栏这两个键在沉浸页隐藏
    if !s.immersive {
    // theme toggle: sun when dark, moon when light
    let tb = l.theme_btn();
    if s.hover_btn == 8 || s.pressed_btn == 8 {
        fill_round(g, tb.left as f32, tb.top as f32, (tb.right - tb.left) as f32,
                   (tb.bottom - tb.top) as f32, 6.0,
                   control_fill(s.hover_btn == 8, s.pressed_btn == 8));
    }
    let tcx = (tb.left + tb.right) as f32 * 0.5;
    let tcy = (tb.top + tb.bottom) as f32 * 0.5;
    let col = if s.hover_btn == 8 { g_text() } else { g_dim() };
    if is_dark() {
        // sun: ring + rays
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(col, 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            let p = ellipse_path(tcx - 3.6, tcy - 3.6, 7.2, 7.2);
            GdipDrawPath(g, pen, p);
            GdipDeletePath(p);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                GdipDrawLine(g, pen, tcx + a.cos() * 6.2, tcy + a.sin() * 6.2,
                             tcx + a.cos() * 8.0, tcy + a.sin() * 8.0);
            }
            GdipDeletePen(pen);
        }
    } else {
        // moon: disc with a bite taken out
        let p = ellipse_path(tcx - 5.6, tcy - 5.6, 11.2, 11.2);
        fill_round(g, tcx - 5.6, tcy - 5.6, 11.2, 11.2, 5.6, col);
        GdipDeletePath(p);
        fill_round(g, tcx - 2.0, tcy - 8.0, 10.0, 10.0, 5.0, ga(255, th().page));
    }

    }

    // minimise / maximise / close
    for i in 0..3 {
        let b = l.wbtn(i);
        let id = 10 + i as u8;
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let close = i == 2;
        // 与其它图标键同一套三档；关闭键保留红色三档（淡红/悬停红/按下深红）
        let fill = if close { close_fill(hot, press) } else { control_fill(hot, press) };
        if fill != 0 { fill_round(g, bx, by, bw, bh, 8.0, fill); }
        let gc = if hot && close { ga(255, (255, 255, 255)) }
                 else if hot { g_text() } else { g_dim() };
        let cx = bx + bw * 0.5;
        let cyy = by + bh * 0.5;
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(gc, 1.3, 2, &mut pen) != 0 || pen.is_null() { continue; }
        match i {
            0 => { GdipDrawLine(g, pen, cx - 5.0, cyy, cx + 5.0, cyy); }
            1 => {
                if IsZoomed(l_hwnd()) != 0 {
                    // 放大状态下的「还原」= 参考图的双错位圆角方框
                    let back = rounded_path(cx - 6.0, cyy - 6.0, 10.0, 10.0, 2.0);
                    let front = rounded_path(cx - 2.0, cyy - 2.0, 10.0, 10.0, 2.0);
                    GdipDrawPath(g, pen, back);
                    GdipDrawPath(g, pen, front);
                    GdipDeletePath(back);
                    GdipDeletePath(front);
                } else {
                    let p = rounded_path(cx - 5.0, cyy - 5.0, 10.0, 10.0, 2.0);
                    GdipDrawPath(g, pen, p);
                    GdipDeletePath(p);
                }
            }
            _ => {
                GdipDrawLine(g, pen, cx - 5.0, cyy - 5.0, cx + 5.0, cyy + 5.0);
                GdipDrawLine(g, pen, cx + 5.0, cyy - 5.0, cx - 5.0, cyy + 5.0);
            }
        }
        GdipDeletePen(pen);
    }
}

/// 标题栏：窗口按钮 / 主题 / 沉浸 / 搜索框；都不中则留给标题条拖拽。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // 沉浸页左上角的「返回」落在标题条里：这里必须放行，否则会被当成拖拽区
    // （标题条兜底会给 h.btn = 13，调用方就不会再问 immersive::hit 了）
    if s.immersive && rect_hit(&l.imm_back_btn(), x, y) {
        return false;
    }
    // self-drawn title strip: window buttons, or the drag handle
    if y < TITLE_H {
        // 沉浸页不显示主题 / 沉浸 / 隐藏三个键，命中也要一致
        if !s.immersive && rect_hit(&l.theme_btn(), x, y) { h.btn = 8; }
        if h.btn == 0 {
            for i in 0..3 {
                if rect_hit(&l.wbtn(i), x, y) { h.btn = 10 + i as u8; }
            }
        }
        if h.btn == 0 && !s.immersive && rect_hit(&l.search_box(), x, y) {
            h.btn = 26; // focus the search field, do not drag the window
        }
        if h.btn == 0 { h.btn = 13; } // caption: drag the window
        return true;
    }
    // 标题条以下不归 top_bar 管：沉浸页的播放键/进度条/歌词由 ui::immersive::hit 接管。
    // 以前这里 `if s.immersive { return true }` 把整页点击吞掉，那些控件一个都点不到。
    false
}

