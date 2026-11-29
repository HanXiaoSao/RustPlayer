//! 多选浮动条：列表底部居中的一条胶囊，承载批量动作。
//!
//! 只在"曲目列表型"页面出现（`State::sel_bar_visible`）；宫格、队列弹窗、
//! 设置页与三个总览页都没有多选概念，不显示也不响应。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{ellipsize, fill_round, text_center_y, text_w};
use crate::state::State;
use crate::theme::{c_dim, c_text, control_fill, g_bar, hov};
use crate::ui::Hit;

/// 动作按钮的 id 基址：60 下一首播放 / 61 加入队列 / 62 收藏 / 63 取消
pub(crate) const BTN_BASE: u8 = 60;
const LABELS: [&str; 4] = ["下一首播放", "加入队列", "收藏", "取消"];

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.sel_bar_visible() { return; }
    let b = l.sel_bar();
    let (x, y) = (b.left as f32, b.top as f32);
    let (w, h) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    elevate(g, x, y, w, h, 22.0, Level::Raised);
    fill_round(g, x, y, w, h, 22.0, g_bar());

    let cy = y + h * 0.5;
    let cnt = format!("已选 {} 首", s.sel_count());
    let label = ellipsize(hdc, &cnt, 12, 600, 84);
    text_center_y(hdc, &label, x + 14.0, cy, c_text(), 12, 600);

    for (i, name) in LABELS.iter().enumerate() {
        let r = l.sel_btn(i);
        let id = BTN_BASE + i as u8;
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        // 取消给一层更淡的底，避免和"执行动作"混为一谈
        let bg = if i == 3 && !hot && !press { hov(8) } else { control_fill(hot, press) };
        let (rx, ry) = (r.left as f32, r.top as f32);
        let (rw, rh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        fill_round(g, rx, ry, rw, rh, rh * 0.5, bg);
        let tw = text_w(hdc, name, 11, 400) as f32;
        text_center_y(hdc, name, rx + (rw - tw) * 0.5, ry + rh * 0.5,
                      if hot { c_text() } else { c_dim() }, 11, 400);
    }
}

/// 浮动条命中：吞掉落在条上的点击，避免穿透到下面的行。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.sel_bar_visible() { return false; }
    if !rect_hit(&l.sel_bar(), x, y) { return false; }
    for i in 0..LABELS.len() {
        if rect_hit(&l.sel_btn(i), x, y) {
            h.btn = BTN_BASE + i as u8;
            return true;
        }
    }
    true   // 落在条上但不在某个键上：也算吞掉
}
