//! 共用控件库：按钮、标题、卡片、开关、分段控件、进度轨的唯一实现。
//!
//! 所有页面（首页 / 歌手 / 专辑 / 详情 / 队列 / 设置 / 沉浸）都从这里取控件，
//! 避免同一控件在不同页面各画一套导致的视觉漂移。几何由调用方给矩形。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::render::gfx::{
    draw_icon, fill_round, fill_round_grad, label,
    rounded_path, text_center_y, text_w, GdipCreatePen1, GdipDeletePath,
    GdipDeletePen, GdipDrawPath,
};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, control_fill, g_accent, g_accent2, g_line, g_line2,
    g_on_accent, g_panel, g_panel2, g_text, g_text2, ga, th,
};
use crate::ui::icons::Icon;

/// 按钮类型：主操作（渐变实心）/ 次要（面板底）/ 幽灵（描边）/ 图标（仅热区）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Primary,
    Secondary,
    Icon,
    /// 图片 / 渐变底上的白色实心按钮（首页 Hero、详情 Banner）
    Light,
    /// 图片 / 渐变底上的半透明按钮
    Ghost,
}

/// 统一按钮：绘制与命中共用同一个矩形，调用方按 id 判定命中。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn button(
    g: *mut c_void, hdc: HDC, r: winapi::shared::windef::RECT,
    kind: ButtonKind, label_text: &str, icon: Option<Icon>,
    hot: bool, press: bool,
) {
    let x = r.left as f32;
    let y = r.top as f32;
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    let radius = h * 0.5;

    match kind {
        ButtonKind::Primary => {
            let (a, b) = if press {
                (g_accent(), g_accent())
            } else if hot {
                (g_accent(), g_accent2())
            } else {
                (ga(240, th().accent), ga(240, th().accent2))
            };
            fill_round_grad(g, x, y, w, h, radius, a, b);
        }
        ButtonKind::Secondary => {
            fill_round(g, x, y, w, h, radius, g_panel2());
        }
        ButtonKind::Icon => {
            let fill = control_fill(hot, press);
            if fill != 0 {
                fill_round(g, x, y, w, h, R_MD, fill);
            }
        }
        ButtonKind::Light => {
            let a = if press { 220 } else if hot { 255 } else { 244 };
            fill_round(g, x, y, w, h, radius, ga(a, (255, 255, 255)));
        }
        ButtonKind::Ghost => {
            let a = if press { 66 } else if hot { 52 } else { 36 };
            fill_round(g, x, y, w, h, radius, ga(a, (255, 255, 255)));
        }
    }

    // GDI 文字要 COLORREF，GDI+ 图标要 ARGB：同一个语义色必须走两条出口
    let fg_text = match kind {
        ButtonKind::Primary => crate::theme::c_on_accent(),
        ButtonKind::Light => crate::theme::rgb((0x1B, 0x12, 0x30)),
        ButtonKind::Ghost => crate::theme::rgb((255, 255, 255)),
        _ => if hot { c_text() } else { crate::theme::c_text2() },
    };
    let fg_icon = match kind {
        ButtonKind::Primary => g_on_accent(),
        ButtonKind::Light => ga(255, (0x1B, 0x12, 0x30)),
        ButtonKind::Ghost => ga(255, (255, 255, 255)),
        _ => if hot { g_text() } else { g_text2() },
    };
    let cy = y + h * 0.5;

    match (label_text.is_empty(), icon) {
        (false, Some(ic)) => {
            let tw = text_w(hdc, label_text, F_SM, W_SEMI) as f32;
            let total = tw + 20.0;
            let start = x + (w - total) * 0.5;
            draw_icon(g, hdc, ic, start + 7.0, cy, 14.0, fg_icon);
            text_center_y(hdc, label_text, start + 20.0, cy, fg_text, F_SM, W_SEMI);
        }
        (false, None) => {
            let tw = text_w(hdc, label_text, F_SM, W_SEMI) as f32;
            text_center_y(hdc, label_text, x + (w - tw) * 0.5, cy, fg_text, F_SM, W_SEMI);
        }
        (true, Some(ic)) => {
            draw_icon(g, hdc, ic, x + w * 0.5, cy, 16.0, fg_icon);
        }
        (true, None) => {}
    }
}

/// 区块标题：`标题 + 右侧可选计数`。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn section_head(
    hdc: HDC, x: f32, cy: f32, title: &str, meta: &str, width: f32,
) {
    label(hdc, title, x, cy, width * 0.6, c_text(), F_2XL, W_BOLD);
    if !meta.is_empty() {
        // 设计稿：标题在左、计数贴右
        crate::render::gfx::label_right(hdc, meta, x + width, cy, width * 0.4,
                                       c_mute(), F_XS, W_REG);
    }
}

/// 页内小标题：设计稿 `.subhead h3{font-size:16px;font-weight:700}`。
pub(crate) unsafe fn subhead(hdc: HDC, x: f32, cy: f32, title: &str, width: f32) {
    label(hdc, title, x, cy, width * 0.6, c_text(), F_XL, W_BOLD);
}

/// 页标题 + 紧随其后的计数（设计稿 `.hello` / `.view-title` 的 `span`：
/// 14/400、`margin-left:10px`）。
///
/// 以前每个页面各自硬编码 `x + 92` / `x + 110` / `x + 70`，标题字数一变
/// 就和计数粘在一起或隔开一大段。这里按**实测标题宽 + 10** 定位，一次修好所有页。
pub(crate) unsafe fn title_with_meta(
    hdc: HDC, x: f32, cy: f32, title: &str, meta: &str, max_w: f32,
) {
    label(hdc, title, x, cy, max_w, c_text(), F_4XL, W_BOLD);
    if meta.is_empty() { return; }
    let tw = crate::render::gfx::text_w(hdc, title, F_4XL, W_BOLD) as f32;
    label(hdc, meta, x + tw + 10.0, cy, (max_w - tw - 10.0).max(40.0),
          c_mute(), F_LG, W_REG);
}

/// 卡片底：圆角面板 + 可选 1px 描边。统一所有卡片/面板的外观。
pub(crate) unsafe fn card(
    g: *mut c_void, x: f32, y: f32, w: f32, h: f32, radius: f32,
) {
    fill_round(g, x, y, w, h, radius, g_panel());
    // 设计稿 `.panel{border:1px solid var(--line)}`
    stroke_round(g, x, y, w, h, radius, g_line());
}

/// 圆角描边（1px）。
pub(crate) unsafe fn stroke_round(
    g: *mut c_void, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32,
) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.0, 2, &mut pen) == 0 && !pen.is_null() {
        let p = rounded_path(x + 0.5, y + 0.5, w - 1.0, h - 1.0, radius);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }
}

/// 开关：`on` 时 accent 底 + 右侧圆点。
pub(crate) unsafe fn switch(g: *mut c_void, x: f32, y: f32, on: bool) {
    let w = 40.0;
    let h = 22.0;
    // 设计稿 `.switch{background:var(--line-2)}`，开启时 `background:var(--accent)`
    fill_round(g, x, y, w, h, h * 0.5, if on { g_accent() } else { g_line2() });
    let cx = if on { x + w - 11.0 } else { x + 11.0 };
    fill_round(g, cx - 8.0, y + 3.0, 16.0, 16.0, 8.0, ga(255, (255, 255, 255)));
}

/// 分段控件：按给定的按钮矩形绘制互斥选项，保证绘制与命中完全同源。
pub(crate) unsafe fn segmented_group(
    g: *mut c_void, hdc: HDC, rects: &[winapi::shared::windef::RECT],
    items: &[&str], active: usize,
) {
    if rects.is_empty() || rects.len() != items.len() {
        return;
    }
    let first = rects[0];
    let last = rects[rects.len() - 1];
    let (x, y) = (first.left as f32 - 4.0, first.top as f32 - 4.0);
    let w = (last.right - first.left) as f32 + 8.0;
    let h = (first.bottom - first.top) as f32 + 8.0;
    fill_round(g, x, y, w, h, R_MD, g_panel2());
    stroke_round(g, x, y, w, h, R_MD, g_line());
    for (i, item) in items.iter().enumerate() {
        let r = rects[i];
        let (rx, ry) = (r.left as f32, r.top as f32);
        let (rw, rh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        if i == active {
            fill_round(g, rx, ry, rw, rh, R_SM, g_accent());
        }
        let (col, wt) = if i == active {
            (crate::theme::c_on_accent(), W_SEMI)
        } else {
            (crate::theme::c_text2(), W_REG)
        };
        let tw = text_w(hdc, item, F_XS, wt) as f32;
        text_center_y(hdc, item, rx + (rw - tw) * 0.5, ry + rh * 0.5, col, F_XS, wt);
    }
}

/// 进度轨：3px 轨道 + 已播填充，`f` 为 0..1。
pub(crate) unsafe fn progress_track(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, f: f32) {
    let f = f.clamp(0.0, 1.0);
    let r = h * 0.5;
    fill_round(g, x, y, w, h, r, ga(30, th().t1));
    if f > 0.0 {
        let fw = (w * f).max(h);
        fill_round_grad(g, x, y, fw, h, r, g_accent(), g_accent2());
    }
}

/// 行悬停/选中底：统一列表行（歌曲 / 歌手 / 专辑 / 队列）。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn row_bg(
    g: *mut c_void, x: f32, y: f32, w: f32, h: f32,
    hover: bool, picked: bool, held: bool,
) {
    let fill = if held || picked { th().active_a }
               else if hover { th().hover_a } else { return };
    fill_round(g, x, y, w, h, R_MD, fill);
}

/// 当前播放指示：左侧 3px 竖条（设计稿 `width:3px;height:20px;border-radius:2px`）。
pub(crate) unsafe fn playing_bar(g: *mut c_void, x: f32, cy: f32) {
    fill_round(g, x, cy - 10.0, 3.0, 20.0, 2.0, g_accent());
}

/// 页内工具按钮（网格 / 列表切换、队列页操作）：胶囊 + 图标 + 文字。
/// `on` = 当前选中（accent 柔和底 + accent 文字）；`hot` = 悬停。
pub(crate) unsafe fn tool_button(
    g: *mut c_void, hdc: HDC, r: winapi::shared::windef::RECT,
    text: &str, icon: Option<Icon>, on: bool, hot: bool,
) {
    let x = r.left as f32;
    let y = r.top as f32;
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    let bg = if on {
        th().accent_soft
    } else if hot {
        th().hover_a
    } else {
        0
    };
    if bg != 0 {
        fill_round(g, x, y, w, h, h * 0.5, bg);
    }
    // 设计稿 `.tool-btn{border:1px solid var(--line-2)}`：选中态背景 accent-soft 且无描边
    if !on {
        stroke_round(g, x, y, w, h, h * 0.5, g_line2());
    }
    let fg_text = if on { crate::theme::c_accent() }
                  else if hot { c_text() } else { crate::theme::c_text2() };
    let fg_icon = if on { g_accent() } else if hot { g_text() } else { g_text2() };
    let fs = F_XS;
    let tw = text_w(hdc, text, fs, if on { W_SEMI } else { W_REG }) as f32;
    let iw = if icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let start = x + (w - tw - iw) * 0.5;
    if let Some(ic) = icon {
        draw_icon(g, hdc, ic, start + 7.0, y + h * 0.5, 14.0, fg_icon);
    }
    text_center_y(hdc, text, start + iw, y + h * 0.5, fg_text, fs,
                  if on { W_SEMI } else { W_REG });
}
