//! 调色板与颜色换算（含搜索框底色）。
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



// ARGB packer for GDI+ (alpha first).
pub(crate) fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}


// ---------------------------------------------------------------------------
// Theme - every colour and alpha the UI uses lives here, so the light/dark
// switch is just one atomic read away.
// ---------------------------------------------------------------------------
pub(crate) struct Theme {
    pub(crate) page: (u8, u8, u8),
    pub(crate) side: (u8, u8, u8),
    pub(crate) bar: (u8, u8, u8),
    pub(crate) menu: (u8, u8, u8),
    pub(crate) text: (u8, u8, u8),
    pub(crate) text2: (u8, u8, u8),
    pub(crate) dim: (u8, u8, u8),
    pub(crate) mute: (u8, u8, u8),
    pub(crate) faint: (u8, u8, u8),
    pub(crate) accent: (u8, u8, u8),
    pub(crate) on_accent: (u8, u8, u8),
    /// translucent overlay colour: white on dark, black on light
    pub(crate) ink: (u8, u8, u8),
    /// scrim painted over the blurred artwork: black in dark mode so white text
    /// reads, white in light mode so the dark text does
    pub(crate) scrim_rgb: (u8, u8, u8),
    pub(crate) shadow_rgb: (u8, u8, u8),
    pub(crate) shadow_a: u8,
    pub(crate) hover_a: u8,
    pub(crate) sel_a: u8,
    pub(crate) chip_a: u8,
    pub(crate) cover_ph: u8,
    pub(crate) scrim: u8,
}


pub(crate) static DARK_T: Theme = Theme {
    page: (0x10, 0x10, 0x12),
    side: (0x17, 0x17, 0x1B),
    bar: (0x1C, 0x1C, 0x21),
    menu: (0x25, 0x25, 0x2C),
    text: (0xF2, 0xF2, 0xF5),
    text2: (0xD6, 0xD6, 0xDC),
    dim: (0x9A, 0x9A, 0xA4),
    mute: (0x5E, 0x5E, 0x68),
    faint: (0x45, 0x45, 0x4E),
    accent: (0xFF, 0xB8, 0x6B),
    on_accent: (0x1A, 0x14, 0x0C),
    ink: (255, 255, 255),
    scrim_rgb: (0, 0, 0),
    shadow_rgb: (0, 0, 0),
    shadow_a: 26,
    hover_a: 9,
    sel_a: 18,
    chip_a: 12,
    cover_ph: 14,
    scrim: 122,
};


pub(crate) static LIGHT_T: Theme = Theme {
    page: (0xF5, 0xF3, 0xF0),
    side: (0xFC, 0xFB, 0xF9),
    bar: (0xFF, 0xFF, 0xFF),
    menu: (0xFF, 0xFF, 0xFF),
    text: (0x1D, 0x1C, 0x1B),
    text2: (0x3A, 0x38, 0x36),
    dim: (0x6E, 0x6A, 0x66),
    mute: (0x8B, 0x85, 0x7D),
    faint: (0xA5, 0x9F, 0x96),
    accent: (0xE0, 0x7A, 0x3C),
    on_accent: (0xFF, 0xFF, 0xFF),
    ink: (0, 0, 0),
    scrim_rgb: (255, 255, 255),
    shadow_rgb: (0, 0, 0),
    shadow_a: 18,
    hover_a: 7,
    sel_a: 11,
    chip_a: 8,
    cover_ph: 9,
    scrim: 182,
};


pub(crate) static DARK_MODE: AtomicBool = AtomicBool::new(true);


pub(crate) fn th() -> &'static Theme {
    if DARK_MODE.load(Ordering::Relaxed) { &DARK_T } else { &LIGHT_T }
}

/// GDI text carries no alpha, so "faded" has to mean blended into the page.
pub(crate) fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

pub(crate) fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub(crate) fn set_dark(v: bool) {
    DARK_MODE.store(v, Ordering::Relaxed);
}


/// GDI COLORREF (0x00BBGGRR).
pub(crate) fn rgb(c: (u8, u8, u8)) -> u32 {
    ((c.2 as u32) << 16) | ((c.1 as u32) << 8) | c.0 as u32
}

/// GDI+ ARGB.
pub(crate) fn ga(a: u8, c: (u8, u8, u8)) -> u32 {
    argb(a, c.0, c.1, c.2)
}


// short accessors used all over the painters
pub(crate) fn c_page() -> u32 { rgb(th().page) }

pub(crate) fn c_text() -> u32 { rgb(th().text) }

pub(crate) fn c_text2() -> u32 { rgb(th().text2) }

pub(crate) fn c_dim() -> u32 { rgb(th().dim) }

pub(crate) fn c_mute() -> u32 { rgb(th().mute) }

pub(crate) fn c_faint() -> u32 { rgb(th().faint) }

pub(crate) fn c_accent() -> u32 { rgb(th().accent) }

pub(crate) fn g_text() -> u32 { ga(255, th().text) }

pub(crate) fn g_dim() -> u32 { ga(255, th().dim) }

pub(crate) fn g_mute() -> u32 { ga(255, th().mute) }

pub(crate) fn g_accent() -> u32 { ga(255, th().accent) }

pub(crate) fn g_text_a(a: u8) -> u32 { ga(a, th().text) }

pub(crate) fn g_side() -> u32 { ga(255, th().side) }

pub(crate) fn g_bar() -> u32 { ga(255, th().bar) }

/// translucent ink overlay (hover / pressed / dividers)
pub(crate) fn hov(a: u8) -> u32 { argb(a, th().ink.0, th().ink.1, th().ink.2) }

pub(crate) fn shadow_col() -> u32 { argb(th().shadow_a, th().shadow_rgb.0, th().shadow_rgb.1, th().shadow_rgb.2) }


/// The capsule and the EDIT must share one fill colour or a seam shows where the
/// control sits inside the drawn box.
pub(crate) fn search_bg() -> (u8, u8, u8) {
    blend(th().page, th().ink, 0.05)
}
