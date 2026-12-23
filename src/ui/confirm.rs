//! 关闭确认对话框（自绘，模态覆盖层）。
//!
//! 用自绘而不是 `TaskDialog`：项目没有 comctl32 v6 manifest，TaskDialog 在
//! 部分机器上根本导不出来；而且自绘能保证配色、圆角、字体与主界面完全一致。
//!
//! 结果落在 `Config::close_action`：0 = 每次询问 / 1 = 最小化到托盘 / 2 = 直接退出。
use std::ptr;

use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{
    fill_round, text, text_center_y, text_w,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipDrawLine,
};
use crate::state::State;
use crate::theme::{
    argb, c_mute, c_on_accent, c_text, c_text2, control_fill, g_accent, g_panel, g_text2, ga,
    hov, th,
};
use crate::ui::Hit;

/// 三个可点区域
pub(crate) const BTN_TRAY: u8 = crate::ui::ids::CONFIRM_TRAY;
pub(crate) const BTN_QUIT: u8 = crate::ui::ids::CONFIRM_QUIT;
pub(crate) const BTN_REMEMBER: u8 = crate::ui::ids::CONFIRM_CHECK;
/// 点卡片外 = 取消。以前这里返回 btn 0 把点击吞掉，一旦 `close_ask` 卡住
/// 就再也点不开任何东西（表现为"点关闭没反应"）。
pub(crate) const BTN_CANCEL: u8 = crate::ui::ids::CONFIRM_OUTSIDE;

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if s.close_ask {
        draw_close_dialog(g, hdc, s, l);
        return;
    }
    if let Some(pi) = s.pl_delete_ask {
        let name = s.cfg.playlists.get(pi).map(|p| p.name.as_str()).unwrap_or("");
        let c = l.confirm_card();
        let (cx, cy) = (c.left as f32, c.top as f32);
        let (cw, ch) = ((c.right - c.left) as f32, (c.bottom - c.top) as f32);
        elevate(g, cx, cy, cw, ch, 14.0, Level::Raised);
        fill_round(g, cx, cy, cw, ch, 14.0, g_panel());
        text(hdc, "删除歌单？", (cx + 20.0) as i32, (cy + 30.0) as i32, c_text(), 16, 700);
        text(hdc, &format!("确定删除歌单《{name}》吗？曲库里的歌曲不会受影响。"),
             (cx + 20.0) as i32, (cy + 70.0) as i32, c_mute(), 11, 400);
        for (i, label) in ["取消", "删除歌单"].iter().enumerate() {
            let r = l.confirm_btn(i);
            let (rx, ry) = (r.left as f32, r.top as f32);
            let (rw, rh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
            let hot = s.hover_btn == if i == 0 { crate::ui::ids::CONFIRM_PL_CANCEL }
                                     else { crate::ui::ids::CONFIRM_PL_DELETE };
            if i == 0 {
                fill_round(g, rx, ry, rw, rh, rh * 0.5, control_fill(hot, false));
                crate::ui::widgets::stroke_round(g, rx, ry, rw, rh, rh * 0.5, hov(60));
                let tw = text_w(hdc, label, 11, 600) as f32;
                text_center_y(hdc, label, rx + (rw - tw) * 0.5, ry + rh * 0.5,
                              if hot { c_text() } else { c_text2() }, 11, 600);
            } else {
                fill_round(g, rx, ry, rw, rh, rh * 0.5, if hot { ga(255, th().close_hover) } else { g_accent() });
                let tw = text_w(hdc, label, 11, 600) as f32;
                text_center_y(hdc, label, rx + (rw - tw) * 0.5, ry + rh * 0.5,
                              c_on_accent(), 11, 600);
            }
        }
        text(hdc, "Esc 取消", (cx + 20.0) as i32, (cy + ch - 28.0) as i32, c_mute(), 10, 400);
    }
}

unsafe fn draw_close_dialog(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {

    // 遮罩：压暗整窗，但不要纯黑（保留一点背景轮廓，和系统模态一致）
    fill_round(g, 0.0, 0.0, l.w, l.h, 0.0, argb(112, 0, 0, 0));

    let c = l.confirm_card();
    let (cx, cy) = (c.left as f32, c.top as f32);
    let (cw, ch) = ((c.right - c.left) as f32, (c.bottom - c.top) as f32);
    elevate(g, cx, cy, cw, ch, 14.0, Level::Raised);
    fill_round(g, cx, cy, cw, ch, 14.0, g_panel());

    // 标题
    text(hdc, "退出 RustPlayer？", (cx + 20.0) as i32, (cy + 22.0) as i32, c_text(), 16, 700);
    // 说明
    text(hdc, "关闭窗口后音乐将停止播放。", (cx + 20.0) as i32, (cy + 52.0) as i32,
         c_mute(), 11, 400);
    text(hdc, "也可以改为最小化到托盘，继续在后台听。", (cx + 20.0) as i32,
         (cy + 70.0) as i32, c_mute(), 11, 400);

    // 复选框
    let cb = l.confirm_check();
    let (bx, by) = (cb.left as f32, cb.top as f32);
    let box_hot = s.hover_btn == BTN_REMEMBER;
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(if box_hot { g_accent() } else { hov(70) }, 1.4, 2, &mut pen) == 0
        && !pen.is_null() {
        let p = crate::render::gfx::rounded_path(bx + 0.5, by + 0.5, 19.0, 19.0, 3.0);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }
    if s.close_remember {
        // 勾：两段折线
        let mut p2: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(g_accent(), 1.8, 2, &mut p2) == 0 && !p2.is_null() {
            GdipDrawLine(g, p2, bx + 4.5, by + 10.0, bx + 8.5, by + 14.5);
            GdipDrawLine(g, p2, bx + 8.5, by + 14.5, bx + 15.5, by + 5.5);
            GdipDeletePen(p2);
        }
    }
    text_center_y(hdc, "记住我的选择", bx + 28.0, by + 10.0,
                  if box_hot { c_text() } else { c_text2() }, 11, 400);

    // 两个动作键
    for (i, label) in ["最小化到托盘", "退出"].iter().enumerate() {
        let r = l.confirm_btn(i);
        let id = if i == 0 { BTN_TRAY } else { BTN_QUIT };
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (rx, ry) = (r.left as f32, r.top as f32);
        let (rw, rh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        if i == 0 {
            // 次要动作：描边胶囊
            fill_round(g, rx, ry, rw, rh, rh * 0.5, control_fill(hot, press));
            let mut p: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(if hot { g_text2() } else { hov(60) }, 1.2, 2, &mut p) == 0
                && !p.is_null() {
                let path = crate::render::gfx::rounded_path(rx + 0.5, ry + 0.5,
                                                            rw - 1.0, rh - 1.0, rh * 0.5);
                GdipDrawPath(g, p, path);
                GdipDeletePath(path);
                GdipDeletePen(p);
            }
            let tw = text_w(hdc, label, 11, 600) as f32;
            text_center_y(hdc, label, rx + (rw - tw) * 0.5, ry + rh * 0.5,
                          if hot { c_text() } else { c_text2() }, 11, 600);
        } else {
            // 主要动作：实心 accent
            let bg = if press { ga(200, th().accent) }
                     else if hot { ga(255, th().accent) } else { g_accent() };
            fill_round(g, rx, ry, rw, rh, rh * 0.5, bg);
            let tw = text_w(hdc, label, 11, 600) as f32;
            text_center_y(hdc, label, rx + (rw - tw) * 0.5, ry + rh * 0.5,
                          c_on_accent(), 11, 600);
        }
    }

    // 提示：Esc 关闭对话框（等同什么都没有发生）
    text(hdc, "Esc 取消", (cx + 20.0) as i32, (cy + ch - 30.0) as i32, c_mute(), 10, 400);
}

/// 对话框开着时吞掉所有点击：只认卡片里的三个区域。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if s.pl_delete_ask.is_some() {
        if rect_hit(&l.confirm_btn(0), x, y) {
            h.btn = crate::ui::ids::CONFIRM_PL_CANCEL;
        } else if rect_hit(&l.confirm_btn(1), x, y) {
            h.btn = crate::ui::ids::CONFIRM_PL_DELETE;
        } else {
            h.btn = BTN_CANCEL;
        }
        return true;
    }
    if !s.close_ask { return false; }
    // 复选框命中区放宽到「框 + 文字」，点文字也能勾上
    let cb = l.confirm_check();
    if x >= cb.left as f32 - 4.0 && x <= cb.left as f32 + 136.0
        && y >= cb.top as f32 - 6.0 && y <= cb.bottom as f32 + 6.0 {
        h.btn = BTN_REMEMBER;
        return true;
    }
    if rect_hit(&l.confirm_btn(0), x, y) {
        h.btn = BTN_TRAY;
        return true;
    }
    if rect_hit(&l.confirm_btn(1), x, y) {
        h.btn = BTN_QUIT;
        return true;
    }
    // 卡片外 = 取消（点穿到底下列表仍然不行，但弹窗必须能关掉）
    h.btn = BTN_CANCEL;
    true
}
