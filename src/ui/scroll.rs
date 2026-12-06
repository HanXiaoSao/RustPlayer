//! 滚动：视口裁剪 + 滚动条的唯一出口。
//!
//! 页面只负责算「内容画在哪」，这里负责两件横切的事：
//! 1. 只让落在视口里的那部分显示出来（GDI 文字与 GDI+ 图形一起裁）；
//! 2. 右缘那根 3px 的比例滑块。
//!
//! 裁剪必须成对：`main_clip` 返回的 token 原样交给 `clip_end`。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::layout::Layout;
use crate::render::gfx::{clip_begin, fill_round};
use crate::theme::ga;

/// 主区内容的视口裁剪：左右各留 4 / 8px，给行高亮与卡片光晕一点余量。
/// 少写一处，滚动时文字就会爬到表头上去（§8.2 / §8.3）。
pub(crate) unsafe fn main_clip(g: *mut c_void, hdc: HDC, l: &Layout,
                               top: f32, h: f32) -> (i32, u32) {
    clip_begin(g, hdc, l.main_x - 4.0, top, l.main_w + 8.0, h)
}

/// 6px 圆角滑块，贴内容区右缘 8px。没有轨道底色；
/// 内容溢出才出现，悬停时加深（`hover` 由 mousemove 写进 State）。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn bar(g: *mut c_void, l: &Layout, top: f32, view_h: f32,
                         scroll: f32, max: f32, content: f32, fade: f32, hover: bool) {
    if max <= 0.5 || content <= view_h + 1.0 { return; }
    let f = fade.clamp(0.0, 1.0);
    // 空闲时也留一点存在感（alpha 150），滚动/悬停时拉满
    let a = 150 + (f * 105.0) as u8;
    let th = crate::theme::th();
    let col = if hover { ga(255, th.scroll_hot) } else { ga(a, th.scroll) };
    let x = l.main_x + l.main_w - 6.0;
    let ratio = (view_h / content).clamp(0.06, 1.0);
    let thumb = (view_h * ratio).max(36.0);
    let travel = (view_h - thumb).max(1.0);
    let y = top + travel * (scroll / max).clamp(0.0, 1.0);
    fill_round(g, x, y, 6.0, thumb, 3.0, col);
}
