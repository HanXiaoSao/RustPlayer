//! 整帧与分区合成：后备缓冲、脏矩形调度。
#![allow(unused_imports)]

pub(crate) mod cover;
pub(crate) mod gfx;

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
use crate::audio::Audio;
use crate::render::gfx::{GdipSetPixelOffsetMode, GdipSetSmoothingMode, fill_rect_gdi};
use crate::layout::{Layout, TITLE_H};
use crate::state::State;
use crate::theme::c_page;
use crate::ui::content::{draw_main, draw_menu};
use crate::ui::immersive::{ImmBg, draw_immersive};
use crate::ui::player_bar::{Chrome, draw_bar_live};
use crate::ui::sidebar::draw_sidebar;
use crate::ui::top_bar::draw_titlebar;


// ---------------------------------------------------------------------------
// Front buffer
// ---------------------------------------------------------------------------
pub(crate) struct BackBuffer {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

impl Default for BackBuffer {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0 }
    }
}

impl BackBuffer {
    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }
    /// `true` means the surface was recreated and everything must be repainted.
    pub(crate) unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32) -> bool {
        if !self.dc.is_null() && self.w == w && self.h == h { return false; }
        self.release();
        if w <= 0 || h <= 0 { return false; }
        let dc = CreateCompatibleDC(ref_dc);
        if dc.is_null() { return false; }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = ptr::null_mut();
        let bmp = CreateDIBSection(ref_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { DeleteDC(dc); return false; }
        ptr::write_bytes(bits as *mut u8, 0xFF, (w as usize) * (h as usize) * 4);
        let old = SelectObject(dc, bmp as HGDIOBJ);
        *self = Self { dc, bmp, old, w, h };
        true
    }
}


// ---------------------------------------------------------------------------
// Frame composition
// ---------------------------------------------------------------------------
pub(crate) unsafe fn paint_all(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                    l: &Layout, chrome: &mut Chrome, imm: &mut ImmBg) {
    GdipSetSmoothingMode(g, 2);
    GdipSetPixelOffsetMode(g, 2);
    fill_rect_gdi(bb, 0, 0, l.w as i32, l.h as i32, c_page());
    if s.immersive {
        draw_immersive(g, hdc, bb, s, a, l, imm);
        draw_titlebar(g, hdc, s, l);
        return;
    }
    draw_titlebar(g, hdc, s, l);
    draw_sidebar(g, hdc, s, l);
    draw_main(g, hdc, s, l);
    chrome.ensure(bb, l, s, a);
    let p = l.bar_panel();
    if !chrome.dc.is_null() {
        BitBlt(bb, p.left, p.top, p.right - p.left, p.bottom - p.top, chrome.dc, 0, 0, SRCCOPY);
    }
    draw_bar_live(g, hdc, s, a, l);
    draw_menu(g, hdc, s, l);
}


pub(crate) unsafe fn paint_panels(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                       l: &Layout, chrome: &mut Chrome, imm: &mut ImmBg, dirty: &RECT) -> RECT {
    GdipSetSmoothingMode(g, 2);
    GdipSetPixelOffsetMode(g, 2);

    let mut acc = RECT { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };
    let touched = |r: RECT, acc: &mut RECT| {
        if r.right <= dirty.left || r.left >= dirty.right
            || r.bottom <= dirty.top || r.top >= dirty.bottom {
            return false;
        }
        acc.left = acc.left.min(r.left);
        acc.top = acc.top.min(r.top);
        acc.right = acc.right.max(r.right);
        acc.bottom = acc.bottom.max(r.bottom);
        true
    };

    if s.immersive {
        // the immersive page owns the whole window; repaint it as one piece
        fill_rect_gdi(bb, 0, 0, l.w as i32, l.h as i32, c_page());
        draw_immersive(g, hdc, bb, s, a, l, imm);
        draw_titlebar(g, hdc, s, l);
        acc.left = 0; acc.top = 0; acc.right = l.w as i32; acc.bottom = l.h as i32;
        return acc;
    }

    let tp = l.title_panel();
    if touched(tp, &mut acc) {
        fill_rect_gdi(bb, 0, 0, l.w as i32, TITLE_H as i32, c_page());
        draw_titlebar(g, hdc, s, l);
    }
    let side = l.side_panel();
    if touched(side, &mut acc) {
        fill_rect_gdi(bb, side.left, side.top, side.right - side.left, side.bottom - side.top, c_page());
        draw_sidebar(g, hdc, s, l);
    }
    let main = l.main_panel();
    if touched(main, &mut acc) {
        fill_rect_gdi(bb, main.left, main.top, main.right - main.left, main.bottom - main.top, c_page());
        draw_main(g, hdc, s, l);
    }
    let bar = l.bar_panel();
    if touched(bar, &mut acc) {
        chrome.ensure(bb, l, s, a);
        if !chrome.dc.is_null() {
            BitBlt(bb, bar.left, bar.top, bar.right - bar.left, bar.bottom - bar.top,
                   chrome.dc, 0, 0, SRCCOPY);
        }
        draw_bar_live(g, hdc, s, a, l);
    }
    acc
}


pub(crate) fn client_size(h: HWND) -> (u32, u32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut r) };
    ((r.right-r.left).max(0) as u32, (r.bottom-r.top).max(0) as u32)
}
