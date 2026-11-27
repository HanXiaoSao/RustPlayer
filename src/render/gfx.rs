//! GDI / GDI+ 绘制原语、文本与字形。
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
use crate::theme::argb;


// ---------------------------------------------------------------------------
// GDI+ flat API
// ---------------------------------------------------------------------------
#[repr(C)]
pub(crate) struct GpStartupInput {
    pub(crate) version: u32,
    pub(crate) debug_event_callback: *mut c_void,
    pub(crate) suppress_background_thread: i32,
    pub(crate) suppress_external_codecs: i32,
}


#[link(name = "gdiplus")]
extern "system" {
    pub(crate) fn GdiplusStartup(token: *mut usize, input: *const GpStartupInput, output: *mut c_void) -> i32;
    pub(crate) fn GdiplusShutdown(token: usize);
    pub(crate) fn GdipCreateFromHDC(hdc: HDC, g: *mut *mut c_void) -> i32;
    pub(crate) fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    pub(crate) fn GdipSetSmoothingMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipSetPixelOffsetMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    pub(crate) fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    pub(crate) fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    pub(crate) fn GdipDeletePen(pen: *mut c_void) -> i32;
    pub(crate) fn GdipCreatePath(mode: i32, path: *mut *mut c_void) -> i32;
    pub(crate) fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32,
                      start: f32, sweep: f32) -> i32;
    pub(crate) fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub(crate) fn GdipClosePathFigure(path: *mut c_void) -> i32;
    pub(crate) fn GdipFillPath(g: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    pub(crate) fn GdipDeletePath(path: *mut c_void) -> i32;
    pub(crate) fn GdipDrawLine(g: *mut c_void, pen: *mut c_void,
                    x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub(crate) fn GdipSetClipRect(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, combine: i32) -> i32;
    pub(crate) fn GdipSetClipPath(g: *mut c_void, path: *mut c_void, combine: i32) -> i32;
    pub(crate) fn GdipResetClip(g: *mut c_void) -> i32;
    // procedural texture
    pub(crate) fn GdipLoadImageFromStream(stream: *mut c_void, image: *mut *mut c_void) -> i32;
    pub(crate) fn GdipDisposeImage(image: *mut c_void) -> i32;
    pub(crate) fn GdipGetImageWidth(image: *mut c_void, width: *mut u32) -> i32;
    pub(crate) fn GdipGetImageHeight(image: *mut c_void, height: *mut u32) -> i32;
    pub(crate) fn GdipDrawImageRectRect(g: *mut c_void, image: *mut c_void,
                             dx: f32, dy: f32, dw: f32, dh: f32,
                             sx: f32, sy: f32, sw: f32, sh: f32,
                             src_unit: i32, attrs: *mut c_void,
                             callback: *mut c_void, data: *mut c_void) -> i32;
    // Stage 5: alpha text, clipping, flat background
    pub(crate) fn GdipAddPathEllipse(path: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    pub(crate) fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipDrawPath(g: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    pub(crate) fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32,
                                 scan0: *mut u8, bitmap: *mut *mut c_void) -> i32;
}


pub(crate) unsafe fn rounded_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let d = rr * 2.0;
    if d <= 0.0 {
        GdipAddPathLine(p, x, y, x + w, y);
        GdipAddPathLine(p, x + w, y, x + w, y + h);
        GdipAddPathLine(p, x + w, y + h, x, y + h);
    } else {
        GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    }
    GdipClosePathFigure(p);
    p
}


// ---------------------------------------------------------------------------
// Drawing primitives
// ---------------------------------------------------------------------------
pub(crate) unsafe fn fill_round(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) != 0 || b.is_null() { return; }
    let p = rounded_path(x, y, w, h, r);
    GdipFillPath(g, b, p);
    GdipDeletePath(p);
    GdipDeleteBrush(b);
}


// ---------------------------------------------------------------------------
// Text (GDI: one cached font per size/weight, ClearType off the DIB)
// ---------------------------------------------------------------------------
thread_local! {
    static FONTS: RefCell<HashMap<(i32, i32), usize>> = RefCell::new(HashMap::new());
}


pub(crate) unsafe fn font_for(size: i32, weight: i32) -> usize {
    FONTS.with(|m| {
        let mut m = m.borrow_mut();
        *m.entry((size, weight)).or_insert_with(|| {
            let face: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
            CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr()) as usize
        })
    })
}


pub(crate) unsafe fn text(hdc: HDC, s: &str, x: i32, y: i32, color: u32, size: i32, weight: i32) {
    let font = font_for(size, weight);
    if font == 0 { return; }
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    SetBkMode(hdc, 1);
    let wide: Vec<u16> = s.encode_utf16().collect();
    TextOutW(hdc, x, y, wide.as_ptr(), wide.len() as i32);
    SelectObject(hdc, old);
}


pub(crate) unsafe fn text_w(hdc: HDC, s: &str, size: i32, weight: i32) -> i32 {
    let font = font_for(size, weight);
    if font == 0 { return 0; }
    let old = SelectObject(hdc, font as *mut c_void);
    let wide: Vec<u16> = s.encode_utf16().collect();
    let mut sz: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
    SelectObject(hdc, old);
    sz.cx
}


pub(crate) unsafe fn text_right(hdc: HDC, s: &str, x_right: i32, y: i32, color: u32, size: i32, weight: i32) {
    let w = text_w(hdc, s, size, weight);
    text(hdc, s, x_right - w, y, color, size, weight);
}


pub(crate) unsafe fn ellipsize(hdc: HDC, s: &str, size: i32, weight: i32, max_w: i32) -> String {
    if text_w(hdc, s, size, weight) <= max_w { return s.to_string(); }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        if text_w(hdc, &cand, size, weight) <= max_w { lo = mid } else { hi = mid - 1 }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}


// ---------------------------------------------------------------------------
// Cover cache: decoded on a worker thread, rounded + masked there, disposed the
// moment a card leaves the viewport.
// ---------------------------------------------------------------------------
pub(crate) const COVER_PX: i32 = 160;

pub(crate) const COVER_RADIUS: f32 = 12.0;


// ---------------------------------------------------------------------------
// Primitives
// ---------------------------------------------------------------------------
/// Card / bar shadow: a couple of translucent rounded rects, never a hard edge.
pub(crate) unsafe fn soft_shadow(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32,
                      spread: f32, alpha: u8, layers: usize) {
    let per = (alpha as f32 / layers as f32).round().max(1.0) as u8;
    for i in 0..layers {
        let t = (i as f32 + 1.0) / layers as f32;
        let grow = spread * t;
        let dy = spread * 0.5 * t;
        fill_round(g, x - grow, y - grow + dy, w + grow * 2.0, h + grow * 2.0,
                   r + grow, argb(per, 0, 0, 0));
    }
}


/// Cover art with rounded corners: GDI+ has no rounded blit, so clip to a path.
pub(crate) unsafe fn draw_cover(g: *mut c_void, img: *mut c_void, x: f32, y: f32, size: f32, radius: f32) {
    let p = rounded_path(x, y, size, size, radius);
    if p.is_null() {
        return;
    }
    GdipSetClipPath(g, p, 1);
    GdipDrawImageRectRect(g, img, x, y, size, size, 0.0, 0.0,
        COVER_PX as f32, COVER_PX as f32, 2,
        ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    GdipResetClip(g);
    GdipDeletePath(p);
}


pub(crate) unsafe fn glyph_play(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (hw, hh) = (s * 0.42, s * 0.48);
    GdipAddPathLine(p, cx - hw * 0.55, cy - hh, cx + hw, cy);
    GdipAddPathLine(p, cx + hw, cy, cx - hw * 0.55, cy + hh);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}


pub(crate) unsafe fn glyph_pause(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let bw = s * 0.16;
    let bh = s * 0.46;
    fill_round(g, cx - s * 0.26, cy - bh, bw, bh * 2.0, 2.0, color);
    fill_round(g, cx + s * 0.10, cy - bh, bw, bh * 2.0, 2.0, color);
}


pub(crate) unsafe fn glyph_skip(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (hw, hh) = (s * 0.26, s * 0.30);
    let bx = cx - dir * s * 0.10;
    GdipAddPathLine(p, bx - dir * hw, cy - hh, bx + dir * hw, cy);
    GdipAddPathLine(p, bx + dir * hw, cy, bx - dir * hw, cy + hh);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
    fill_round(g, cx + dir * s * 0.24, cy - hh, 2.0, hh * 2.0, 1.0, color);
}


/// gear: one ring plus eight teeth, reads fine at 15 px
pub(crate) unsafe fn glyph_gear(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r * 0.62, cy - r * 0.62, r * 1.24, r * 1.24);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::PI / 4.0;
        GdipDrawLine(g, pen, cx + a.cos() * (r * 0.78), cy + a.sin() * (r * 0.78),
                     cx + a.cos() * r, cy + a.sin() * r);
    }
    GdipDeletePen(pen);
}


/// two crossing arrows: the shuffle mark
pub(crate) unsafe fn glyph_shuffle(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let (l, r, h) = (cx - s, cx + s, s * 0.55);
    GdipDrawLine(g, pen, l, cy + h, cx + s * 0.3, cy - h);
    GdipDrawLine(g, pen, cx + s * 0.3, cy - h, r - 2.5, cy - h);
    GdipDrawLine(g, pen, r - 4.0, cy - h - 2.4, r, cy - h);
    GdipDrawLine(g, pen, r - 4.0, cy - h + 2.4, r, cy - h);
    GdipDrawLine(g, pen, l, cy - h, cx + s * 0.3, cy + h);
    GdipDrawLine(g, pen, cx + s * 0.3, cy + h, r - 2.5, cy + h);
    GdipDrawLine(g, pen, r - 4.0, cy + h - 2.4, r, cy + h);
    GdipDrawLine(g, pen, r - 4.0, cy + h + 2.4, r, cy + h);
    GdipDeletePen(pen);
}


/// three stacked lines with a small play mark: "play in order"
pub(crate) unsafe fn glyph_sequence(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    for i in 0..3 {
        let y = cy - s * 0.55 + i as f32 * s * 0.55;
        fill_round(g, cx - s * 0.2, y - 0.9, s * 1.2, 1.8, 0.9, color);
    }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s, cy - s * 0.62, cx - s * 0.35, cy - s * 0.62);
    GdipAddPathLine(p, cx - s * 0.35, cy - s * 0.62, cx - s * 0.35, cy + s * 0.62);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() {
        GdipFillPath(g, b, p);
        GdipDeleteBrush(b);
    }
    GdipDeletePath(p);
}


pub(crate) unsafe fn glyph_search(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.5, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx + r * 0.7, cy + r * 0.7, cx + r * 1.55, cy + r * 1.55);
    GdipDeletePen(pen);
}


pub(crate) unsafe fn glyph_chevron(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.8, 2, &mut pen) != 0 || pen.is_null() { return; }
    GdipDrawLine(g, pen, cx + dir * s * 0.3, cy - s * 0.45, cx - dir * s * 0.25, cy);
    GdipDrawLine(g, pen, cx - dir * s * 0.25, cy, cx + dir * s * 0.3, cy + s * 0.45);
    GdipDeletePen(pen);
}


pub(crate) unsafe fn glyph_disc(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    fill_round(g, cx - r * 0.24, cy - r * 0.24, r * 0.48, r * 0.48, r * 0.24, color);
    GdipDeletePen(pen);
}


pub(crate) unsafe fn glyph_clock(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx, cy - r * 0.5, cx, cy);
    GdipDrawLine(g, pen, cx, cy, cx + r * 0.45, cy + r * 0.28);
    GdipDeletePen(pen);
}


pub(crate) unsafe fn glyph_list(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    for i in 0..3 {
        let y = cy - s * 0.5 + i as f32 * s * 0.5;
        fill_round(g, cx - s * 0.55, y - 1.0, s * 1.1, 2.0, 1.0, color);
    }
}


pub(crate) unsafe fn glyph_speaker(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s * 0.5, cy - s * 0.22, cx - s * 0.2, cy - s * 0.22);
    GdipAddPathLine(p, cx - s * 0.2, cy - s * 0.22, cx + s * 0.15, cy - s * 0.52);
    GdipAddPathLine(p, cx + s * 0.15, cy - s * 0.52, cx + s * 0.15, cy + s * 0.52);
    GdipAddPathLine(p, cx + s * 0.15, cy + s * 0.52, cx - s * 0.2, cy + s * 0.22);
    GdipAddPathLine(p, cx - s * 0.2, cy + s * 0.22, cx - s * 0.5, cy + s * 0.22);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}




pub(crate) unsafe fn glyph_heart(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // two lobes + a triangle: readable at 13 px, no font glyph needed
    fill_round(g, cx - s * 0.85, cy - s * 0.55, s * 0.9, s * 0.9, s * 0.45, color);
    fill_round(g, cx - s * 0.05, cy - s * 0.55, s * 0.9, s * 0.9, s * 0.45, color);
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s * 0.83, cy + s * 0.05, cx + s * 0.83, cy + s * 0.05);
    GdipAddPathLine(p, cx + s * 0.83, cy + s * 0.05, cx, cy + s * 0.9);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}



pub(crate) unsafe fn ellipse_path(x: f32, y: f32, w: f32, h: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathEllipse(p, x, y, w, h);
    GdipClosePathFigure(p);
    p
}


/// Solid fill straight through GDI: no brush lifetime to manage.
pub(crate) unsafe fn fill_rect_gdi(dc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    if brush.is_null() { return; }
    let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    FillRect(dc, &mut r, brush);
    DeleteObject(brush as HGDIOBJ);
}
