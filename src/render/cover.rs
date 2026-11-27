//! 封面解码（GDI+ 解图 + 圆角缩放）与后台解码线程。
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
use crate::render::gfx::{COVER_PX, COVER_RADIUS, GdipCreateBitmapFromScan0, GdipCreateFromHDC, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectRect, GdipGetImageHeight, GdipGetImageWidth, GdipLoadImageFromStream, GdipSetInterpolationMode, GdipSetSmoothingMode};

#[link(name = "ole32")]
extern "system" {
    pub(crate) fn CreateStreamOnHGlobal(h: *mut c_void, delete_on_release: i32,
                             stream: *mut *mut c_void) -> i32;
}


pub(crate) struct CoverJob {
    pub(crate) album: usize,
    pub(crate) path: String,
    pub(crate) offset: u64,
    pub(crate) len: u32,
    pub(crate) gen: u64,
}

pub(crate) struct CoverDone {
    pub(crate) album: usize,
    pub(crate) gen: u64,
    pub(crate) pix: Vec<u8>,
}


pub(crate) struct Cover {
    pub(crate) img: *mut c_void,
    /// GdipCreateBitmapFromScan0 borrows this buffer: it must outlive `img`
    pub(crate) _pix: Vec<u8>,
    pub(crate) id: usize,
}

impl Cover {
    pub(crate) unsafe fn new(pix: Vec<u8>, id: usize) -> Option<Cover> {
        let mut img: *mut c_void = ptr::null_mut();
        let hr = GdipCreateBitmapFromScan0(COVER_PX, COVER_PX, COVER_PX * 4, 0x0026_200A,
            pix.as_ptr() as *mut u8, &mut img);
        if hr != 0 || img.is_null() { return None; }
        Some(Cover { img, _pix: pix, id })
    }
    pub(crate) unsafe fn dispose(&mut self) {
        if !self.img.is_null() {
            GdipDisposeImage(self.img);
            self.img = ptr::null_mut();
        }
    }
}


/// Decode a FLAC picture block straight to a 160x160 RGBA tile. Runs off the UI
/// thread: a 1500px JPEG costs 10-30 ms, which would be visible while scrolling.
pub(crate) unsafe fn decode_cover(path: &str, offset: u64, len: u32) -> Option<Vec<u8>> {
    if len == 0 || len > 20_000_000 { return None; }
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; len as usize];
    if f.read_exact(&mut bytes).is_err() { return None; }

    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if hmem.is_null() { return None; }
    let dst = GlobalLock(hmem) as *mut u8;
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    GlobalUnlock(hmem);
    let mut stream: *mut c_void = ptr::null_mut();
    if CreateStreamOnHGlobal(hmem, 1, &mut stream) != 0 { return None; }
    let mut img: *mut c_void = ptr::null_mut();
    if GdipLoadImageFromStream(stream, &mut img) != 0 || img.is_null() {
        (*(stream as *mut IUnknown)).Release();
        return None;
    }

    let mut iw = 0u32;
    let mut ih = 0u32;
    GdipGetImageWidth(img, &mut iw);
    GdipGetImageHeight(img, &mut ih);
    if iw == 0 || ih == 0 {
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }

    // draw into a scratch 32bpp surface, then copy the pixels out
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
    bmi.bmiHeader.biWidth = COVER_PX;
    bmi.bmiHeader.biHeight = -COVER_PX;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut c_void = ptr::null_mut();
    let bmp = CreateDIBSection(ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits,
        ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }
    ptr::write_bytes(bits as *mut u8, 0, (COVER_PX * COVER_PX * 4) as usize);

    let dc = CreateCompatibleDC(ptr::null_mut());
    if dc.is_null() {
        DeleteObject(bmp as HGDIOBJ);
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }
    let old = SelectObject(dc, bmp as HGDIOBJ);
    let mut g: *mut c_void = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, 2);
        GdipSetInterpolationMode(g, 7);
        let side = iw.min(ih) as f32;
        let sx = (iw as f32 - side) * 0.5;
        let sy = (ih as f32 - side) * 0.5;
        GdipDrawImageRectRect(g, img, 0.0, 0.0, COVER_PX as f32, COVER_PX as f32,
            sx, sy, side, side, 2, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        GdipDeleteGraphics(g);
    }
    SelectObject(dc, old);
    DeleteDC(dc);

    // GDI+ does not reliably write alpha into a DIB, so the rounded mask is
    // applied by hand: 1px analytic coverage of the rounded square.
    let mut out = vec![0u8; (COVER_PX * COVER_PX * 4) as usize];
    ptr::copy_nonoverlapping(bits as *const u8, out.as_mut_ptr(), out.len());
    let n = COVER_PX as f32;
    for y in 0..COVER_PX {
        let py = y as f32 + 0.5;
        for x in 0..COVER_PX {
            let px = x as f32 + 0.5;
            let d = sd_round_box(px, py, n * 0.5, n * 0.5, n * 0.5, n * 0.5, COVER_RADIUS);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let i = ((y * COVER_PX + x) * 4) as usize;
            out[i + 3] = (cov * 255.0 + 0.5) as u8;
        }
    }

    DeleteObject(bmp as HGDIOBJ);
    GdipDisposeImage(img);
    (*(stream as *mut IUnknown)).Release();
    Some(out)
}


/// signed distance to an axis-aligned rounded box
pub(crate) fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}


pub(crate) fn cover_worker(rx: Receiver<CoverJob>, tx: Sender<CoverDone>) {
    while let Ok(job) = rx.recv() {
        let pix = unsafe { decode_cover(&job.path, job.offset, job.len) }.unwrap_or_default();
        // GDI+ decodes the full-size artwork to build a 160px tile; the heap it
        // grabs for a 1400px JPEG stays committed unless it is compacted.
        unsafe {
            let heap = GetProcessHeap();
            if !heap.is_null() { HeapCompact(heap, 0); }
        }
        if tx.send(CoverDone { album: job.album, gen: job.gen, pix }).is_err() { break; }
    }
}
