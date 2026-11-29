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
use crate::theme::{hov, is_dark};

/// 主区内容的视口裁剪：左右各留 4 / 8px，给行高亮与卡片光晕一点余量。
/// 少写一处，滚动时文字就会爬到表头上去（§8.2 / §8.3）。
pub(crate) unsafe fn main_clip(g: *mut c_void, hdc: HDC, l: &Layout,
                               top: f32, h: f32) -> (i32, u32) {
    clip_begin(g, hdc, l.main_x - 4.0, top, l.main_w + 8.0, h)
}

/// 细轨 + 比例滑块，贴在内容区右缘。
/// `fade` 0 = 藏起来，1 = 完全可见：只在滚动时亮相，停手后自己淡出。
pub(crate) unsafe fn bar(g: *mut c_void, l: &Layout, top: f32, view_h: f32,
                         scroll: f32, max: f32, content: f32, fade: f32) {
    if max <= 0.5 || content <= view_h + 1.0 || fade <= 0.02 {
        return;
    }
    let f = fade.clamp(0.0, 1.0);
    let a = |base: u8| ((base as f32) * f) as u8;
    let x = l.main_x + l.main_w - 7.0;
    fill_round(g, x, top, 3.0, view_h, 1.5, hov(a(12)));
    let ratio = (view_h / content).clamp(0.06, 1.0);
    let thumb = (view_h * ratio).max(30.0);
    let travel = (view_h - thumb).max(1.0);
    let y = top + travel * (scroll / max).clamp(0.0, 1.0);
    fill_round(g, x, y, 3.0, thumb, 1.5,
               hov(a(if is_dark() { 80 } else { 70 })));
}
