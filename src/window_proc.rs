//! 两个窗口过程：主窗口（非客户区/缩放/关闭）与画布（鼠标/右键/拖放）。
//!
//! 它们只负责把消息翻译成"待处理事件"，不直接改业务状态——原始 wndproc 里
//! 拿不到 `State`，所以统一写成静态量/`Mutex`，由绘制线程消费。
use std::ptr;
use std::sync::atomic::Ordering;

use winapi::um::wingdi::{CreateSolidBrush, DeleteObject, SetBkColor, SetTextColor};

use winapi::shared::minwindef::{LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HDC, HGDIOBJ, HWND, POINT, RECT};
use winapi::um::winuser::{
    CallWindowProcW, GetClientRect, InvalidateRect, GetMonitorInfoW,
    FillRect,
    IsZoomed, MonitorFromWindow, ScreenToClient, KillTimer, WM_ACTIVATE, WM_TIMER, WM_ERASEBKGND, WM_MOUSEMOVE,
    WM_MOUSELEAVE, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_RBUTTONDOWN, WM_SIZE, WM_COMMAND, WM_HOTKEY, WM_SETTINGCHANGE,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    HTTRANSPARENT, SIZE_MINIMIZED, WA_INACTIVE, NCCALCSIZE_PARAMS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use crate::search_edit::{edit_brush, edit_pending_store, edit_text, hover_left, track_leave,
    pl_edit_pending_store, pl_edit_text, PL_EDIT_HWND};
use crate::theme::{c_bg, c_text, rgb, search_bg};
use crate::{
    CANVAS_HWND, EDIT_HWND, OLD_CANVAS_PROC, OLD_FRAME_PROC,
    RIGHT_CLICK, EN_CHANGE_CODE, RESIZE_BAND, SEARCH_FIRE, SEARCH_TIMER,
    TOAST_FIRE, TOAST_TIMER,
};

pub(crate) unsafe extern "system" fn frame_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    // 托盘 / 媒体键 / 「关闭到托盘」都先在这里截住：窗口过程拿不到 State，
    // 只把动作记进 tray::PENDING，再用 Notice 唤醒事件循环统一执行。
    if let Some(ret) = crate::tray::handle_message(hwnd, msg, w, l) {
        return ret;
    }
    match msg {
        WM_HOTKEY => {
            if crate::hotkeys::on_hotkey(w) {
                crate::tray::wake();
            }
            0
        }
        WM_SETTINGCHANGE => {
            crate::THEME_CHANGED.store(true, Ordering::Relaxed);
            crate::tray::wake();
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
        WM_NCCALCSIZE if w != 0 => {
            let p = l as *mut NCCALCSIZE_PARAMS;
            if p.is_null() {
                return 0;
            }
            if IsZoomed(hwnd) != 0 {
                // A maximised thick-frame window is inflated by the resize frame.
                // Shrinking the client by that padding (the old approach) leaves an
                // 8 px strip of whatever is behind it along the top and sides.
                // Snapping to the monitor work area instead gives a client that is
                // both gap-free and free of clipped content.
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
                    (*p).rgrc[0] = mi.rcWork;
                }
            }
            0
        }
        WM_ERASEBKGND => {
            // The window class ships a white brush. Whenever Windows erases the
            // background (resize, first paint) that white shows up as a strip
            // around the canvas. Erase in the page colour and swallow the message.
            let hdc = w as HDC;
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            let br = CreateSolidBrush(c_bg());
            if !br.is_null() {
                FillRect(hdc, &r, br);
                DeleteObject(br as HGDIOBJ);
            }
            1
        }
        WM_ACTIVATE if (w as u32 & 0xFFFF) == WA_INACTIVE as u32 => {
            // alt-tab / clicking another app: nothing is hovered any more.
            // Still pass it on: nwg tracks activation state for its own events.
            hover_left();
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
        WM_SIZE if w == SIZE_MINIMIZED => {
            hover_left();
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
        WM_COMMAND => {
            let code = ((w >> 16) & 0xFFFF) as u32;
            if EDIT_HWND != 0 && (l as HWND) == (EDIT_HWND as HWND) && code == EN_CHANGE_CODE {
                // park the text; the paint applies it to the state and re-arms
                // the 300 ms debounce
                edit_pending_store(edit_text());
                let cv = CANVAS_HWND as HWND;
                if !cv.is_null() {
                    InvalidateRect(cv, ptr::null(), 0);
                }
                return 0;
            }
            if PL_EDIT_HWND != 0 && (l as HWND) == (PL_EDIT_HWND as HWND) && code == EN_CHANGE_CODE {
                pl_edit_pending_store(pl_edit_text());
                let cv = CANVAS_HWND as HWND;
                if !cv.is_null() {
                    InvalidateRect(cv, ptr::null(), 0);
                }
                return 0;
            }
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC
            if (EDIT_HWND != 0 && (l as HWND) == (EDIT_HWND as HWND))
                || (PL_EDIT_HWND != 0 && (l as HWND) == (PL_EDIT_HWND as HWND)) => {
            let hdc = w as HDC;
            SetTextColor(hdc, c_text());
            SetBkColor(hdc, rgb(search_bg()));
            edit_brush() as LRESULT
        }
        WM_TIMER if w == SEARCH_TIMER => {
            KillTimer(hwnd, SEARCH_TIMER);
            SEARCH_FIRE.store(true, Ordering::Relaxed);
            let c = CANVAS_HWND as HWND;
            if !c.is_null() {
                InvalidateRect(c, ptr::null(), 0);
            }
            0
        }
        WM_TIMER if w == TOAST_TIMER => {
            KillTimer(hwnd, TOAST_TIMER);
            TOAST_FIRE.store(true, Ordering::Relaxed);
            let c = CANVAS_HWND as HWND;
            if !c.is_null() {
                InvalidateRect(c, ptr::null(), 0);
            }
            0
        }
        // WM_NCACTIVATE / WM_NCPAINT are deliberately forwarded to DefWindowProc
        // (default arm below): swallowing them skips the DWM frame-state update
        // and Windows drops the native window shadow. The client owns the whole
        // window rect via WM_NCCALCSIZE, so there is no non-client area to paint.
        WM_NCHITTEST => {
            let mut pt = POINT { x: (l & 0xFFFF) as i16 as i32,
                                 y: ((l >> 16) & 0xFFFF) as i16 as i32 };
            ScreenToClient(hwnd, &mut pt);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            let left = pt.x < RESIZE_BAND;
            let right = pt.x >= r.right - RESIZE_BAND;
            let top = pt.y < RESIZE_BAND;
            let bottom = pt.y >= r.bottom - RESIZE_BAND;
            (if top && left { HTTOPLEFT } else if top && right { HTTOPRIGHT }
             else if bottom && left { HTBOTTOMLEFT } else if bottom && right { HTBOTTOMRIGHT }
             else if left { HTLEFT } else if right { HTRIGHT }
             else if top { HTTOP } else if bottom { HTBOTTOM }
             else { HTCLIENT }) as LRESULT
        }
        _ => {
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
    }
}

/// The canvas covers the whole client, so it has to hand the edge band back to
/// the parent, otherwise the resize borders would never be hit.
pub(crate) unsafe extern "system" fn canvas_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        // re-arm the one-shot leave notice
        track_leave(hwnd);
    }
    if msg == WM_MOUSELEAVE {
        hover_left();
        return 0;
    }
    if msg == WM_RBUTTONDOWN {
        // 记下坐标，让 paint 去决定弹不弹菜单（那里才有 State）。
        // 注意：WM_RBUTTONDOWN 的 lParam **已经是客户区坐标**，再 ScreenToClient
        // 会按窗口位置平移一次，命中点整体跑偏 —— 表现为"右键好几次才出菜单"。
        let pt = POINT { x: (l & 0xFFFF) as i16 as i32, y: ((l >> 16) & 0xFFFF) as i16 as i32 };
        *RIGHT_CLICK.lock().unwrap_or_else(|e| e.into_inner()) = Some((pt.x, pt.y));
        InvalidateRect(hwnd, std::ptr::null(), 0);
        return 0;
    }
    if msg == WM_ERASEBKGND {
        // the canvas paints every pixel itself; erasing first only causes a
        // white flash while a resize is in flight
        return 1;
    }
    if msg == WM_NCHITTEST {
        let mut pt = POINT { x: (l & 0xFFFF) as i16 as i32, y: ((l >> 16) & 0xFFFF) as i16 as i32 };
        ScreenToClient(hwnd, &mut pt);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut r);
        if pt.x < RESIZE_BAND || pt.y < RESIZE_BAND
            || pt.x >= r.right - RESIZE_BAND || pt.y >= r.bottom - RESIZE_BAND {
            return HTTRANSPARENT as LRESULT;
        }
        return HTCLIENT as LRESULT;
    }
    let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(OLD_CANVAS_PROC);
    CallWindowProcW(Some(old), hwnd, msg, w, l)
}
