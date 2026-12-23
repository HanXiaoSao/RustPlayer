//! 鼠标左键按下：决定这次按下属于哪种手势（音量拖拽 / 进度拖拽 / 行拖拽 / 标题栏）。
//!
//! 真正的动作大多在松手时才发生（见 `click`）；这里只负责建立拖拽状态并抢捕获。
use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;

use winapi::shared::windef::{HWND, POINT};
use winapi::um::winuser::{
    GetCursorPos, GetFocus, InvalidateRect, ReleaseCapture, ScreenToClient, SendMessageW,
    SetCapture, SetFocus, HTCAPTION, WM_NCLBUTTONDOWN,
};

use crate::app::now_ms;
use crate::audio::Audio;
use crate::layout::Layout;
use crate::render::client_size;
use crate::state::State;
use crate::ui::{hit_test, ids};
use crate::{refresh_tip, EDIT_HWND, VOL_LAST_MS};

pub(crate) fn on_press(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND, wh: HWND) {
let (cw, chh) = client_size(ch);
let l = Layout::new(cw as f32, chh as f32);
let mut pt: POINT = unsafe { std::mem::zeroed() };
unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
// 点搜索框以外任何地方：立刻把焦点还给主窗口。
// 以前只有 EDIT 自己丢焦点才重绘，而画布不可聚焦 → 高亮框一直挂着。
{
    let b = l.search_box();
    let f = l.pl_filter_box();
    let inside = (pt.x >= b.left && pt.x < b.right
        && pt.y >= b.top && pt.y < b.bottom)
        || (pt.x >= f.left && pt.x < f.right
            && pt.y >= f.top && pt.y < f.bottom);
    let fcs = unsafe { GetFocus() };
    let on_edit = (unsafe { EDIT_HWND } != 0 && fcs == unsafe { EDIT_HWND } as HWND)
        || (unsafe { crate::search_edit::PL_EDIT_HWND } != 0
            && fcs == unsafe { crate::search_edit::PL_EDIT_HWND } as HWND);
    if !inside && on_edit {
        unsafe { SetFocus(ch); InvalidateRect(ch, ptr::null(), 0); }
    }
}
// 菜单开着时不进入任何拖拽（音量/进度/队列行），点哪都交给松手那一步
if state.borrow().ctx.is_some() { return; }
// 音量横向轨常驻：在轨上按下即开始拖拽
{
    let (tx, ty, tw, th) = l.volume(true);
    let (x, y) = (pt.x as f32, pt.y as f32);
    if tw > 1.0 && x >= tx - 8.0 && x <= tx + tw + 8.0
        && y >= ty - 12.0 && y <= ty + th + 12.0 {
        let v = ((x - tx) / tw).clamp(0.0, 1.0);
        {
            let mut s = state.borrow_mut();
            s.vol_drag = true;
            s.cfg.volume = v;
            if v > 0.001 { s.vol_before_mute = v; }
            s.tip_x = x; s.tip_y = y;
            unsafe { refresh_tip(ch, &s, &l); }
        }
        audio.shared.set_volume(v);
        unsafe {
            SetCapture(ch);
            VOL_LAST_MS = now_ms();
            InvalidateRect(ch, &l.bar_panel(), 0);
        }
        return;
    }
}
// 底栏进度条：按下即进入拖拽。拖动期间只更新预览位置，松手才真的 seek。
{
    let (px, py, pw, ph) = l.progress();
    let (x, y) = (pt.x as f32, pt.y as f32);
    let dragging = { let s = state.borrow(); !s.immersive && s.current.is_some() };
    if dragging && pw > 4.0
        && x >= px - 8.0 && x <= px + pw + 8.0
        && y >= py - 12.0 && y <= py + ph + 12.0 {
        let p = ((x - px) / pw).clamp(0.0, 1.0);
        {
            let mut s = state.borrow_mut();
            s.prog_drag = true;
            s.prog_prev = Some(p);
            unsafe { refresh_tip(ch, &s, &l); }
        }
        unsafe {
            SetCapture(ch);
            InvalidateRect(ch, &l.bar_panel(), 0);
        }
        return;
    }
}
let (drag, pressed, dragged_row) = {
    let mut s = state.borrow_mut();
    let h = hit_test(&s, &l, pt.x as f32, pt.y as f32);
    if h.btn == ids::CAPTION {
        (true, 0u8, None)
    } else {
        s.pressed_btn = h.btn;
        s.pressed_row = h.row;
        s.pressed_nav = h.nav;
        s.pressed_folder = h.folder;
        s.queue_pressed = h.queue_row;
        // 按在队列行上就进入"可拖"状态；没移动 = 单击，落点等于原位、重排是空操作
        if let Some(i) = h.queue_row {
            s.queue_drag = Some(i);
            s.queue_drop = i;
        }
        (false, h.btn, h.queue_row)
    }
};
if drag {
    unsafe {
        ReleaseCapture();
        SendMessageW(wh, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
    }
} else {
    if dragged_row.is_some() {
        unsafe { SetCapture(ch); }
    }
    if pressed != 0 {
        // show the press before the action fires on button-up
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
    }
}
}
