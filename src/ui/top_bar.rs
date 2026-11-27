//! 自绘标题条：品牌、搜索框、主题 / 沉浸 / 窗口按钮。
#![allow(unused_imports)]

use native_windows_gui as nwg;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use winapi::ctypes::c_void;
use winapi::shared::minwindef::{LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HDC, HGDIOBJ, HBITMAP, HWND, POINT, RECT, SIZE};
use winapi::um::heapapi::{GetProcessHeap, HeapCompact};
use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use winapi::um::shellapi::DragAcceptFiles;
use winapi::um::unknwnbase::IUnknown;
use winapi::um::winbase::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use winapi::um::winuser::{ReleaseCapture, SetCapture, ShowWindow};
use winapi::um::wingdi::{BitBlt, CreateDIBSection, CreateCompatibleDC, CreateFontW, DeleteDC,
    CreateSolidBrush, DeleteObject, GetTextExtentPoint32W, SelectObject, SetBkMode,
    SetStretchBltMode, StretchBlt, COLORONCOLOR, SetBkColor,
    SetTextColor, BITMAPINFO, BI_RGB, DIB_RGB_COLORS, SRCCOPY, TextOutW};
use winapi::um::winuser::{CallWindowProcW, GetClientRect, GetCursorPos, GetMonitorInfoW,
    GetSystemMetrics, GetWindowRect, MonitorFromWindow, PostMessageW, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
    InvalidateRect, IsIconic, IsZoomed, FillRect, LoadImageW, ScreenToClient, SendMessageW,
    SetClassLongPtrW, SetWindowLongPtrW, GetWindowLongPtrW, SetWindowPos, GCLP_HBRBACKGROUND,
    GCLP_HICON, GCLP_HICONSM, GWLP_WNDPROC,
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSCREEN,
    SM_CXSMICON, SM_CYSCREEN, SM_CYICON, SM_CYSMICON, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_NOMOVE, SWP_NOSIZE, WM_SETICON, WS_EX_ACCEPTFILES, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTCAPTION,
    SetTimer, KillTimer, WM_TIMER, WM_KEYDOWN, WM_SETFONT, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, CreateWindowExW, GetWindowTextW, SetWindowTextW, SetFocus, GetFocus,
    WS_CHILD, WS_VISIBLE, WS_CLIPSIBLINGS, WS_CLIPCHILDREN, ES_LEFT, ES_AUTOHSCROLL,
    ES_NOHIDESEL,
    TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE, WM_MOUSEMOVE, WM_MOUSELEAVE, WM_ACTIVATE,
    WA_INACTIVE, WM_SIZE, SIZE_MINIMIZED, HWND_TOP, GetDoubleClickTime,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HTTRANSPARENT, NCCALCSIZE_PARAMS,
    SW_MINIMIZE, SW_MAXIMIZE, WM_CLOSE, WM_ERASEBKGND, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCPAINT,
    WM_NCLBUTTONDOWN, WS_CAPTION, GWL_STYLE, GWL_EXSTYLE, WS_EX_CLIENTEDGE,
    WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_EX_DLGMODALFRAME};
use crate::render::gfx::{GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, ellipse_path, fill_round, glyph_disc, glyph_search, rounded_path, text};
use crate::layout::{Layout, TITLE_H, rect_hit};
use crate::{EDIT_HWND, l_hwnd};
use crate::state::State;
use crate::theme::{argb, c_text, g_accent, g_dim, g_mute, g_text, ga, hov, is_dark, search_bg, th};
use crate::ui::Hit;


// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------
pub(crate) unsafe fn draw_titlebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let cy = TITLE_H * 0.5;
    glyph_disc(g, 26.0, cy, 6.5, g_accent());
    // 12 px text sits ~6 px above its baseline box: keeps the optical centre at cy
    text(hdc, "RustPlayer", 40, (cy - 6.0) as i32, c_text(), 12, 600);

    // search field - the strip is the only chrome we own, so it doubles as the
    // command bar. Only the backdrop is drawn here: the text, caret and IME live
    // in the native EDIT child that sits on top.
    if !s.immersive {
        let sb = l.search_box();
        let (sx, sy) = (sb.left as f32, sb.top as f32);
        let (sw, sh) = ((sb.right - sb.left) as f32, (sb.bottom - sb.top) as f32);
        let editing = unsafe { EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND };
        let shot = s.hover_btn == 26;
        let spress = s.pressed_btn == 26;
        // the fill must stay identical to the EDIT brush or a seam shows where
        // the control sits inside the capsule, so hover is a ring instead
        fill_round(g, sx, sy, sw, sh, 8.0, ga(255, search_bg()));
        if shot && !editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(hov(if spress { 60 } else { 34 }), 1.0, 2, &mut pen) == 0
                && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 7.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        if editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(g_accent(), 1.0, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 7.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        glyph_search(g, sx + 16.0, sy + sh * 0.5, 5.0,
                     if editing || shot { g_text() } else { g_mute() });
    }

    // expand / collapse into the immersive player
    let ib = l.immersive_btn();
    if s.hover_btn == 9 || s.pressed_btn == 9 {
        fill_round(g, ib.left as f32, ib.top as f32, (ib.right - ib.left) as f32,
                   (ib.bottom - ib.top) as f32, 6.0,
                   hov(if s.pressed_btn == 9 { 26 } else { 14 }));
    }
    let icx = (ib.left + ib.right) as f32 * 0.5;
    let icy = (ib.top + ib.bottom) as f32 * 0.5;
    let icol = if s.immersive { g_accent() } else { g_dim() };
    if s.immersive {
        // collapse: chevron down inside a tray
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(icol, 1.5, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, icx - 4.5, icy - 3.0, icx, icy + 2.5);
            GdipDrawLine(g, pen, icx, icy + 2.5, icx + 4.5, icy - 3.0);
            GdipDrawLine(g, pen, icx - 6.0, icy + 5.5, icx + 6.0, icy + 5.5);
            GdipDeletePen(pen);
        }
    } else {
        // expand: four corner brackets
        for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let x = icx + dx * 5.0;
            let y = icy + dy * 5.0;
            fill_round(g, if dx < 0.0 { x } else { x - 5.0 }, y - 1.0, 5.0, 2.0, 1.0, icol);
            fill_round(g, x - 1.0, if dy < 0.0 { y } else { y - 5.0 }, 2.0, 5.0, 1.0, icol);
        }
    }

    // theme toggle: sun when dark, moon when light
    let tb = l.theme_btn();
    if s.hover_btn == 8 || s.pressed_btn == 8 {
        fill_round(g, tb.left as f32, tb.top as f32, (tb.right - tb.left) as f32,
                   (tb.bottom - tb.top) as f32, 6.0,
                   hov(if s.pressed_btn == 8 { 26 } else { 14 }));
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

    // minimise / maximise / close
    for i in 0..3 {
        let b = l.wbtn(i);
        let id = 10 + i as u8;
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let close = i == 2;
        if hot || press {
            fill_round(g, bx, by, bw, bh, 6.0,
                       if close { if press { argb(255, 0xA3, 0x22, 0x16) }
                                  else { argb(255, 0xC4, 0x2B, 0x1C) } }
                       else { hov(if press { 30 } else { 16 }) });
        }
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
                    GdipDrawLine(g, pen, cx - 4.0, cyy - 4.0, cx + 2.0, cyy - 4.0);
                    GdipDrawLine(g, pen, cx + 2.0, cyy - 4.0, cx + 2.0, cyy + 2.0);
                    GdipDrawLine(g, pen, cx - 2.0, cyy - 2.0, cx + 4.0, cyy - 2.0);
                    GdipDrawLine(g, pen, cx - 2.0, cyy - 2.0, cx - 2.0, cyy + 4.0);
                    GdipDrawLine(g, pen, cx - 4.0, cyy + 4.0, cx + 2.0, cyy + 4.0);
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
    // self-drawn title strip: window buttons, or the drag handle
    if y < TITLE_H {
        if rect_hit(&l.theme_btn(), x, y) { h.btn = 8; }
        else if rect_hit(&l.immersive_btn(), x, y) { h.btn = 9; }
        else {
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
    if s.immersive { return true; }
    false
}

