//! 入口：GDI+ 启动、窗口与 WNDPROC、搜索框子控件、事件循环。
//! 绘制委托给 `render` / `ui`，业务委托给 `app`，状态在 `state`。
#![allow(unused_imports)]

pub(crate) mod app;
pub(crate) mod audio;
mod config;
pub(crate) mod flac;
pub(crate) mod layout;
pub(crate) mod lyrics;
pub(crate) mod render;
pub(crate) mod state;
pub(crate) mod theme;
pub(crate) mod ui;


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


// ---------------------------------------------------------------------------
// Frameless window plumbing
//
// The caption is stripped from the style but WS_THICKFRAME stays on, so DWM
// still draws the drop shadow and the resize frame. WM_NCCALCSIZE then tells
// Windows the client covers the whole window (minus the inflated frame when
// maximised, which is the bit that otherwise clips 8 px off every edge).
// ---------------------------------------------------------------------------
use crate::app::{add_folder, add_paths, now_ms, play_at, reload_library, rescan_library, step_track, want_set, wide, window_box};
use crate::audio::start_audio;
use crate::render::cover::{CoverDone, CoverJob, cover_worker};
use crate::render::gfx::{GdipCreateFromHDC, GdipDeleteGraphics, GdiplusShutdown, GdiplusStartup, GpStartupInput, font_for};
use crate::layout::Layout;
use crate::lyrics::lyric_index;
use crate::render::{BackBuffer, client_size, paint_all, paint_panels};
use crate::state::{Mode, PlayMode, SortKey, State, View};
use crate::theme::{c_page, c_text, is_dark, rgb, search_bg, set_dark};
use crate::ui::content::{az_jump, locate_current};
use crate::ui::immersive::{ImmBg, LYR_SLOT};
use crate::ui::hit_test;
use crate::ui::player_bar::Chrome;

static mut VOL_LAST_MS: u64 = 0;

static mut OLD_FRAME_PROC: usize = 0;

pub(crate) static mut MAIN_HWND: usize = 0;

static mut CANVAS_HWND: usize = 0;

/// search debounce: the timer only flips this flag, the paint applies the query
static SEARCH_FIRE: AtomicBool = AtomicBool::new(false);

const SEARCH_TIMER: usize = 11;


/// The search field is a real Win32 EDIT child: it owns the caret, the selection,
/// the clipboard and the IME, which is the only way typing reliably works for a
/// window that paints itself. The canvas only draws the capsule underneath.
pub(crate) static mut EDIT_HWND: usize = 0;

static mut OLD_EDIT_PROC: usize = 0;

static mut EDIT_BRUSH: usize = 0;

static mut EDIT_BRUSH_COLOR: u32 = 0;

/// text pushed by EN_CHANGE; consumed by the paint, which owns the app state.
/// Wrapped in a Mutex for interior mutability: a `static mut` here would force
/// a `&mut` to a static, which is UB under the 2024 rules.
static EDIT_PENDING: Mutex<Option<String>> = Mutex::new(None);

static mut EDIT_SHOWN: bool = true;

/// the pointer left the window / the app lost activation: hover has to be dropped
static HOVER_LEAVE: AtomicBool = AtomicBool::new(false);

/// true while the pointer sits on the search EDIT, whose moves the canvas never sees
static mut EDIT_HOVER: bool = false;


const EM_SETCUEBANNER: u32 = 0x1501;

const EN_CHANGE_CODE: u32 = 0x0300;

pub(crate) fn l_hwnd() -> HWND { unsafe { MAIN_HWND as HWND } }

static mut OLD_CANVAS_PROC: usize = 0;


const RESIZE_BAND: i32 = 6;


unsafe fn edit_brush() -> HBRUSH {
    let col = rgb(search_bg());
    if EDIT_BRUSH == 0 || EDIT_BRUSH_COLOR != col {
        if EDIT_BRUSH != 0 {
            DeleteObject(EDIT_BRUSH as HGDIOBJ);
        }
        EDIT_BRUSH = CreateSolidBrush(col) as usize;
        EDIT_BRUSH_COLOR = col;
    }
    EDIT_BRUSH as HBRUSH
}


/// Ask for the one-shot WM_MOUSELEAVE. The contract is per-call: every
/// WM_MOUSEMOVE has to re-arm it or the notice never arrives again.
unsafe fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut t);
}


/// Hover lives in the app state, which the window procs cannot reach safely.
/// Park a flag and let the next paint clear it.
unsafe fn hover_left() {
    HOVER_LEAVE.store(true, Ordering::Relaxed);
    let cv = CANVAS_HWND as HWND;
    if !cv.is_null() {
        InvalidateRect(cv, ptr::null(), 0);
    }
}


unsafe fn edit_place(l: &Layout) {
    let e = EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    let b = l.search_box();
    // HWND_TOP: the canvas covers the whole client and paints itself, so a child
    // created after it ends up *below* it and the typed text stays invisible.
    SetWindowPos(e, HWND_TOP, b.left + 28, b.top + 3,
                 (b.right - b.left) - 38, (b.bottom - b.top) - 6,
                 SWP_NOACTIVATE);
}


pub(crate) unsafe fn edit_set_text(t: &str) {
    let e = EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    let w = wide(t);
    SetWindowTextW(e, w.as_ptr());
}

/// EN_CHANGE parks the box text here; the canvas paint picks it up.
fn edit_pending_store(t: String) {
    let mut g = EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *g = Some(t);
}

fn edit_pending_take() -> Option<String> {
    let mut g = EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    g.take()
}


unsafe fn edit_text() -> String {
    let e = EDIT_HWND as HWND;
    if e.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(e, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}


unsafe fn edit_show(on: bool) {
    let e = EDIT_HWND as HWND;
    if e.is_null() || EDIT_SHOWN == on {
        return;
    }
    EDIT_SHOWN = on;
    ShowWindow(e, if on { 5 } else { 0 }); // SW_SHOW / SW_HIDE
}


/// ESC clears the field, Enter just leaves it - both are the edit control's own
/// key events, so the field has to be subclassed to see them.
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        // moves over the child never reach the canvas, so a button hovered right
        // before would stay lit forever
        track_leave(hwnd);
        if !EDIT_HOVER {
            EDIT_HOVER = true;
            hover_left();
        }
    }
    if msg == WM_MOUSELEAVE {
        EDIT_HOVER = false;
        return 0;
    }
    if msg == WM_KEYDOWN {
        match w as i32 {
            0x1B => {
                let empty = wide("");
                SetWindowTextW(hwnd, empty.as_ptr());
                SetFocus(MAIN_HWND as HWND);
                return 0;
            }
            0x0D => {
                SetFocus(MAIN_HWND as HWND);
                return 0;
            }
            _ => {}
        }
    }
    if OLD_EDIT_PROC == 0 {
        return 0;
    }
    let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(OLD_EDIT_PROC);
    CallWindowProcW(Some(old), hwnd, msg, w, l)
}


unsafe fn create_search_edit(parent: HWND) {
    if EDIT_HWND != 0 {
        return;
    }
    let class = wide("EDIT");
    let style = WS_CHILD | WS_VISIBLE | ES_LEFT | ES_AUTOHSCROLL | ES_NOHIDESEL;
    let e = CreateWindowExW(0, class.as_ptr(), ptr::null(), style,
                            0, 0, 120, 20, parent, ptr::null_mut(), ptr::null_mut(),
                            ptr::null_mut());
    if e.is_null() {
        return;
    }
    EDIT_HWND = e as usize;
    SendMessageW(e, WM_SETFONT, font_for(12, 400), 1);
    let cue = wide("搜索歌曲、歌手、专辑");
    SendMessageW(e, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
    OLD_EDIT_PROC = SetWindowLongPtrW(e, GWLP_WNDPROC, edit_proc as *const () as isize) as usize;
    // the canvas is a sibling that covers everything; without this the field is
    // focusable and typeable but painted over
    SetWindowPos(e, HWND_TOP, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}


unsafe extern "system" fn frame_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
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
            let br = CreateSolidBrush(c_page());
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
            let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(OLD_FRAME_PROC);
            CallWindowProcW(Some(old), hwnd, msg, w, l)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC
            if EDIT_HWND != 0 && (l as HWND) == (EDIT_HWND as HWND) => {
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
        // no title bar, so nothing outside the client may be painted. Without
        // these two, activation repaints the (empty) frame in the border colour
        // and that shows up as a bright rim along the top edge.
        WM_NCACTIVATE => 1,
        WM_NCPAINT => 0,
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
unsafe extern "system" fn canvas_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_MOUSEMOVE {
        // re-arm the one-shot leave notice
        track_leave(hwnd);
    }
    if msg == WM_MOUSELEAVE {
        hover_left();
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


/// Strip the caption, keep the frame, and hook both window procs.
unsafe fn make_frameless(wh: HWND, canvas: HWND) {
    // Hooks go on FIRST. The FRAMECHANGED below has to be answered by
    // frame_proc; if it runs while the default proc is still installed the
    // client keeps the inset of the old caption frame, and Windows paints that
    // 8 px band in the system border colour - the white strip on top and sides.
    OLD_FRAME_PROC = SetWindowLongPtrW(wh, GWLP_WNDPROC, frame_proc as *const () as isize) as usize;
    OLD_CANVAS_PROC = SetWindowLongPtrW(canvas, GWLP_WNDPROC, canvas_proc as *const () as isize) as usize;

    let style = GetWindowLongPtrW(wh, GWL_STYLE);
    SetWindowLongPtrW(wh, GWL_STYLE, style & !(WS_CAPTION as isize));
    // the search field is a real child control: the frame must not paint over it
    // and the canvas must leave its rectangle alone
    SetWindowLongPtrW(wh, GWL_STYLE,
        GetWindowLongPtrW(wh, GWL_STYLE) | WS_CLIPCHILDREN as isize);
    SetWindowLongPtrW(canvas, GWL_STYLE,
        GetWindowLongPtrW(canvas, GWL_STYLE) | WS_CLIPSIBLINGS as isize);
    // any *edge* style left over draws a 1 px system-coloured rim inside the
    // window rect, which is exactly the white line we are getting rid of
    let ex = GetWindowLongPtrW(wh, GWL_EXSTYLE);
    let edges = (WS_EX_CLIENTEDGE | WS_EX_STATICEDGE | WS_EX_WINDOWEDGE | WS_EX_DLGMODALFRAME) as isize;
    SetWindowLongPtrW(wh, GWL_EXSTYLE, ex & !edges);

    // drop the class background brush: with it, Windows erases the window white
    // before anything is drawn
    SetClassLongPtrW(wh, GCLP_HBRBACKGROUND, 0);

    SetWindowPos(wh, ptr::null_mut(), 0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | 0x0020 /*FRAMECHANGED*/);

    set_dwm_border(wh);
}


/// Windows 11 paints a 1 px frame around any window that still owns
/// WS_THICKFRAME (which we keep for the drop shadow). Ask DWM to use the page
/// colour so the line disappears. Pre-22000 ignores the attribute.
unsafe fn set_dwm_border(hwnd: HWND) {
    let dwm = LoadLibraryW(wide("dwmapi.dll").as_ptr());
    if dwm.is_null() {
        return;
    }
    let p = GetProcAddress(dwm, b"DwmSetWindowAttribute\0".as_ptr() as *const i8);
    if p.is_null() {
        return;
    }
    let set_attr: unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32 =
        std::mem::transmute(p);
    const DWMWA_BORDER_COLOR: u32 = 34;
    let color: u32 = c_page(); // COLORREF, same packing DWM expects
    set_attr(hwnd, DWMWA_BORDER_COLOR, &color as *const u32 as *const c_void, 4);
}


// ---------------------------------------------------------------------------
// Stage 4: window icon taken from the embedded PE resource
// ---------------------------------------------------------------------------
/// Resource id assigned by build.rs (`1 ICON "assets/icon.ico"`).
const ICON_RESOURCE_ID: usize = 1;


/// Attach the embedded icon as ICON_BIG (taskbar, Alt-Tab) and ICON_SMALL
/// (title bar). Asking LoadImageW for the exact system-metric size makes
/// Windows pick the matching image out of the multi-resolution .ico instead of
/// rescaling a single bitmap, which is what keeps 16 px crisp.
unsafe fn install_window_icon(hwnd: HWND) {
    let hinst = GetModuleHandleW(ptr::null());
    if hinst.is_null() { return; }
    let name = ICON_RESOURCE_ID as *const u16; // MAKEINTRESOURCEW(1)
    let big = LoadImageW(hinst, name, IMAGE_ICON, GetSystemMetrics(SM_CXICON),
        GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR);
    let small = LoadImageW(hinst, name, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR);
    // Handles stay alive for the whole process; Windows does not copy them.
    if !big.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
        SetClassLongPtrW(hwnd, GCLP_HICON, big as isize);
    }
    if !small.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        SetClassLongPtrW(hwnd, GCLP_HICONSM, small as isize);
    }
}


fn main() {
    let input = GpStartupInput { version: 1, debug_event_callback: ptr::null_mut(),
        suppress_background_thread: 0, suppress_external_codecs: 0 };
    let mut token = 0usize;
    assert_eq!(unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) }, 0);

    // settings first: theme and volume have to be right before the first paint
    let cfg = config::Config::load();
    set_dark(cfg.dark);
    let start_box = cfg.window;
    let start_max = cfg.maximized;

    let audio = Arc::new(start_audio());
    audio.shared.set_volume(cfg.volume);

    // cover decoding lives on its own thread: a 1500px JPEG is 10-30 ms and the
    // grid would stutter while scrolling if that ran on the UI thread
    let (job_tx, job_rx) = channel::<CoverJob>();
    let (done_tx, done_rx) = channel::<CoverDone>();
    thread::spawn(move || cover_worker(job_rx, done_tx));

    let state = Rc::new(RefCell::new(State {
        tracks: Vec::new(), albums: Vec::new(), current: None,
        view: View::Library, order: Vec::new(), recent: Vec::new(),
        mode: if cfg.view_mode == "grid" { Mode::Grid } else { Mode::List },
        sort: SortKey::Title, menu_open: false, hover_menu: None,
        hover_folder: None, hover_nav_folder: None,
        album_order: Vec::new(),
        scroll_grid: 0.0, scroll_list: 0.0,
        hover_card: None, hover_row: None, hover_nav: 0, hover_btn: 0,
        liked: cfg.liked.iter().cloned().collect(),
        shuffle: Vec::new(), shuffle_pos: 0, play_mode: PlayMode::Sequential,
        folder_filter: None,
        search_input: String::new(), search_query: String::new(),
        hover_letter: None, selected: None, last_click: None,
        vol_drag: false, pressed_btn: 0, pressed_row: None,
        pressed_nav: 0, pressed_folder: None,
        cfg,
        covers: HashMap::new(), pending: HashSet::new(), failed: HashSet::new(),
        want: Vec::new(),
        cover_gen: 1, cover_seq: 1, lrc: Vec::new(), lrc_idx: -1,
        immersive: false, lrc_y: 0.0, anim: false,
    }));
    // Usage: RustPlayer.exe <folder-or-flac> [start_index]
    let mut paths: Vec<String> = Vec::new();
    let mut start_index = 0usize;
    for a in std::env::args().skip(1) {
        if let Ok(i) = a.parse::<usize>() { start_index = i; } else { paths.push(a); }
    }

    nwg::init().expect("nwg init");
    let mut window = nwg::Window::default();
    nwg::Window::builder()
        .size((1280, 800))
        .title("RustPlayer - Stage6")
        .flags(nwg::WindowFlags::MAIN_WINDOW | nwg::WindowFlags::VISIBLE)
        .ex_flags(WS_EX_ACCEPTFILES as u32)
        .build(&mut window).expect("window failed");

    let mut canvas = nwg::ExternCanvas::default();
    nwg::ExternCanvas::builder().parent(Some(&window)).build(&mut canvas).expect("canvas failed");

    let wh = window.handle.hwnd().unwrap();
    let ch = canvas.handle.hwnd().unwrap();
    unsafe {
        make_frameless(wh, ch);
        MAIN_HWND = wh as usize;
        CANVAS_HWND = ch as usize;
        install_window_icon(wh);
    }
    unsafe { DragAcceptFiles(wh, 1); }
    let (w, h) = client_size(wh);
    unsafe {
        SetWindowPos(ch, ptr::null_mut(), 0, 0, w as i32, h as i32,
            SWP_NOZORDER | SWP_NOACTIVATE);
        create_search_edit(wh);
        edit_place(&Layout::new(w as f32, h as f32));
    }

    let pending = Arc::new(AtomicUsize::new(0));
    let anim = Arc::new(AtomicBool::new(false));
    // Ticker: the bar only needs 5 Hz, and covers only need a nudge while some
    // are still decoding. Nothing wakes up when paused with a full grid.
    {
        let sh = audio.shared.clone();
        let win = wh as usize;
        let cv = ch as usize;
        let pend = pending.clone();
        let anim_t = anim.clone();
        thread::spawn(move || {
            let mut last_sec = usize::MAX;
            let mut beat = 0u32;
            loop {
                let busy = anim_t.load(Ordering::Relaxed);
                thread::sleep(std::time::Duration::from_millis(if busy { 16 } else { 40 }));
                if busy {
                    if unsafe { IsIconic(win as HWND) } == 0 {
                        unsafe { InvalidateRect(cv as HWND, ptr::null(), 0); }
                    }
                    continue;
                }
                let waiting = pend.load(Ordering::Relaxed) > 0;
                let playing = sh.playing.load(Ordering::Relaxed);
                if !waiting && !playing { continue; }
                if unsafe { IsIconic(win as HWND) } != 0 { continue; }
                let (cw, chh) = client_size(win as HWND);
                let l = Layout::new(cw as f32, chh as f32);
                if waiting {
                    let r = l.main_panel();
                    unsafe { InvalidateRect(cv as HWND, &r, 0); }
                }
                if !playing { continue; }
                beat += 1;
                let done = sh.frames_out.load(Ordering::Relaxed)
                    .saturating_sub(sh.track_start.load(Ordering::Relaxed));
                let sec = done / 88_200;
                if sec != last_sec || beat % 5 == 0 {
                    last_sec = sec;
                    let r = l.bar_panel();
                    unsafe { InvalidateRect(cv as HWND, &r, 0); }
                }
            }
        });
    }

    // the library is whatever the config remembers, plus whatever was handed to
    // the exe on this run - there is no separate database to go stale
    {
        let saved = state.borrow().cfg.folders.clone();
        let mut all: Vec<String> = saved;
        for p in &paths {
            if !all.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                all.push(p.clone());
            }
        }
        if !all.is_empty() {
            add_paths(&state, &all);
        }
        // a folder given on the command line becomes part of the library
        let mut s = state.borrow_mut();
        let mut dirty = false;
        for p in &paths {
            if Path::new(p).is_dir()
                && !s.cfg.folders.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                s.cfg.folders.push(p.clone());
                dirty = true;
            }
        }
        if dirty {
            s.cfg.save();
        }
    }
    if !paths.is_empty() && !state.borrow().tracks.is_empty() {
        let n = state.borrow().tracks.len();
        play_at(&state, &audio, start_index.min(n - 1));
    }

    let canvas_handle = canvas.handle.clone();
    let window_handle = window.handle.clone();
    let cb_state = state.clone();
    let cb_audio = audio.clone();
    let back = Rc::new(RefCell::new(BackBuffer::default()));
    let cb_back = back.clone();
    let chrome = Rc::new(RefCell::new(Chrome::default()));
    let cb_chrome = chrome.clone();
    let imm = Rc::new(RefCell::new(ImmBg::default()));
    let cb_imm = imm.clone();
    let cb_anim = anim.clone();
    let cb_jobs = job_tx.clone();
    let cb_done = done_rx;
    let cb_pending = pending.clone();

    let _events = nwg::full_bind_event_handler(&window.handle, move |evt, data, handle| {
        match evt {
            nwg::Event::OnPaint if handle == canvas_handle => {
                let paint = data.on_paint();
                let ps = paint.begin_paint();
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                unsafe {
                    let mut bb = cb_back.borrow_mut();
                    let recreated = bb.ensure(ps.hdc, cw as i32, chh as i32);
                    if bb.dc.is_null() { paint.end_paint(&ps); return; }
                    let mut g: *mut c_void = ptr::null_mut();
                    if GdipCreateFromHDC(bb.dc, &mut g) != 0 || g.is_null() {
                        paint.end_paint(&ps);
                        return;
                    }
                    let mut s = cb_state.borrow_mut();
                    // the cursor left the window: drop every hover, then paint
                    // one full frame so nothing stays lit
                    let stale = HOVER_LEAVE.swap(false, Ordering::Relaxed);
                    if stale {
                        s.hover_btn = 0;
                        s.hover_nav = 0;
                        s.hover_card = None;
                        s.hover_row = None;
                        s.hover_menu = None;
                        s.hover_folder = None;
                        s.hover_nav_folder = None;
                        s.hover_letter = None;
                        s.pressed_btn = 0;
                        s.pressed_row = None;
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                    }
                    if let Some(t) = edit_pending_take() {
                        if t != s.search_input {
                            s.search_input = t;
                            if s.search_input.is_empty() {
                                s.apply_search(String::new());
                                KillTimer(wh, SEARCH_TIMER);
                            } else {
                                // 300 ms after the last keystroke
                                SetTimer(wh, SEARCH_TIMER, 300, None);
                            }
                        }
                    }
                    edit_show(!s.immersive);
                    if SEARCH_FIRE.swap(false, Ordering::Relaxed) {
                        let q = s.search_input.clone();
                        s.apply_search(q);
                    }
                    if !s.lrc.is_empty() {
                        let done = cb_audio.shared.frames_out.load(Ordering::Relaxed)
                            .saturating_sub(cb_audio.shared.track_start.load(Ordering::Relaxed));
                        let ms = (done as u64) * 1000 / 44_100;
                        s.lrc_idx = lyric_index(&s.lrc, ms);
                    }

                    // what this frame wants on screen, then sync the cache
                    s.want = want_set(&s, &l);
                    s.sync_covers(&cb_done, &cb_jobs);
                    cb_pending.store(s.pending.len(), Ordering::Relaxed);

                    cb_anim.store(s.anim, Ordering::Relaxed);
                    let mut chm = cb_chrome.borrow_mut();
                    let mut imm = cb_imm.borrow_mut();
                    let d = &ps.rcPaint;
                    let full = recreated || stale || s.menu_open
                        || (d.left <= 0 && d.top <= 0
                            && d.right >= cw as i32 && d.bottom >= chh as i32);
                    if full {
                        paint_all(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut chm, &mut imm);
                        BitBlt(ps.hdc, 0, 0, cw as i32, chh as i32, bb.dc, 0, 0, SRCCOPY);
                    } else {
                        let r = paint_panels(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut chm, &mut imm, d);
                        if r.right > r.left && r.bottom > r.top {
                            BitBlt(ps.hdc, r.left, r.top, r.right - r.left, r.bottom - r.top,
                                   bb.dc, r.left, r.top, SRCCOPY);
                        }
                    }
                    GdipDeleteGraphics(g);
                }
                paint.end_paint(&ps);
            }
            nwg::Event::OnMouseWheel
                if handle == canvas_handle || handle == window_handle => {
                let d = match data { nwg::EventData::OnMouseWheel(d) => d, _ => 0 };
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                let step = d as f32 / 120.0;
                let mut s = cb_state.borrow_mut();
                let searching = !s.search_query.is_empty();
                if searching {
                    let n = s.search_results().len();
                    let max = (n as f32 * l.row_h - l.list_view_h(View::Library)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, max);
                } else if s.view == View::Settings {
                    // nothing to scroll on the settings page
                } else if s.view == View::Library {
                    // The library can show either surface; advance both offsets so
                    // whichever one is on screen follows the wheel. The idle one
                    // costs nothing and is clamped to its own content anyway.
                    let gmax = s.grid_max_scroll(&l);
                    s.scroll_grid = (s.scroll_grid - step * 90.0).clamp(0.0, gmax);
                    let lmax = (s.order.len() as f32 * l.row_h
                        - l.list_view_h(View::Library)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, lmax);
                } else {
                    let content = s.order.len() as f32 * l.row_h;
                    let max = (content - l.list_view_h(s.view)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, max);
                }
                drop(s);
                let r = l.main_panel();
                unsafe { InvalidateRect(ch, &r, 0); }
            }
            nwg::Event::OnMouseMove if handle == canvas_handle => {
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                let mut pt: POINT = unsafe { std::mem::zeroed() };
                unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
                let (x, y) = (pt.x as f32, pt.y as f32);
                {
                    // dragging the volume: paint every move, hit the mixer at 30 ms
                    let mut s = cb_state.borrow_mut();
                    if s.vol_drag {
                        let (vx, _, vw, _) = l.volume();
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        s.cfg.volume = v;
                        drop(s);
                        let now = now_ms();
                        let due = unsafe { now.saturating_sub(VOL_LAST_MS) >= 30 };
                        if due {
                            unsafe { VOL_LAST_MS = now; }
                            cb_audio.shared.set_volume(v);
                        }
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                        return;
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let menu_hover = if s.menu_open { h.menu } else { None };
                let changed = s.hover_nav != h.nav || s.hover_btn != h.btn
                    || s.hover_card != h.card || s.hover_row != h.row
                    || s.hover_menu != menu_hover || s.hover_folder != h.folder
                    || s.hover_nav_folder != h.nav_folder || s.hover_letter != h.letter;
                s.hover_nav = h.nav;
                s.hover_btn = h.btn;
                s.hover_card = h.card;
                s.hover_row = h.row;
                s.hover_menu = menu_hover;
                s.hover_folder = h.folder;
                s.hover_nav_folder = h.nav_folder;
                s.hover_letter = h.letter;
                drop(s);
                if changed {
                    unsafe {
                        InvalidateRect(ch, &l.main_panel(), 0);
                        InvalidateRect(ch, &l.side_panel(), 0);
                        InvalidateRect(ch, &l.bar_panel(), 0);
                    }
                }
            }
            nwg::Event::OnMousePress(nwg::MousePressEvent::MousePressLeftDown)
                if handle == canvas_handle => {
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                let mut pt: POINT = unsafe { std::mem::zeroed() };
                unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
                {
                    // volume strip: grab the thumb and follow the pointer
                    let (vx, vy, vw, vh) = l.volume();
                    let (x, y) = (pt.x as f32, pt.y as f32);
                    if x >= vx - 20.0 && x <= vx + vw + 10.0
                        && y >= vy - 12.0 && y <= vy + vh + 12.0 {
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        {
                            let mut s = cb_state.borrow_mut();
                            s.vol_drag = true;
                            s.cfg.volume = v;
                        }
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            SetCapture(ch);
                            VOL_LAST_MS = now_ms();
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                let (drag, pressed) = {
                    let mut s = cb_state.borrow_mut();
                    let h = hit_test(&s, &l, pt.x as f32, pt.y as f32);
                    if h.btn == 13 {
                        (true, 0u8)
                    } else {
                        s.pressed_btn = h.btn;
                        s.pressed_row = h.row;
                        s.pressed_nav = h.nav;
                        s.pressed_folder = h.folder;
                        (false, h.btn)
                    }
                };
                if drag {
                    unsafe {
                        ReleaseCapture();
                        SendMessageW(wh, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                    }
                } else if pressed != 0 {
                    // show the press before the action fires on button-up
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                }
            }
            nwg::Event::OnMousePress(nwg::MousePressEvent::MousePressLeftUp)
                if handle == canvas_handle => {
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                let mut pt: POINT = unsafe { std::mem::zeroed() };
                unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
                let (x, y) = (pt.x as f32, pt.y as f32);
                {
                    let mut s = cb_state.borrow_mut();
                    if s.vol_drag {
                        s.vol_drag = false;
                        let (vx, _, vw, _) = l.volume();
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        s.cfg.volume = v;
                        s.cfg.save();
                        drop(s);
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            ReleaseCapture();
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                {
                    let mut s = cb_state.borrow_mut();
                    if s.pressed_btn != 0 || s.pressed_row.is_some()
                        || s.pressed_nav != 0 || s.pressed_folder.is_some() {
                        s.pressed_btn = 0;
                        s.pressed_row = None;
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let mut redraw_main = false;
                let mut redraw_bar = false;
                let mut redraw_side = false;

                if h.btn == 26 {
                    // the field is a real control; give it the keyboard
                    unsafe {
                        let e = EDIT_HWND as HWND;
                        if !e.is_null() {
                            SetFocus(e);
                        }
                    }
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                // any click elsewhere takes the keyboard back from the field
                unsafe {
                    if EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND {
                        SetFocus(wh);
                        InvalidateRect(ch, ptr::null(), 0);
                    }
                }

                if h.btn == 8 {
                    let dark = !is_dark();
                    set_dark(dark);
                    unsafe { set_dwm_border(wh); }
                    s.cfg.dark = dark;
                    s.cfg.save();
                    // the EDIT paints with its own brush; nudge it or it keeps
                    // the previous theme's fill
                    unsafe {
                        let e = EDIT_HWND as HWND;
                        if !e.is_null() {
                            InvalidateRect(e, ptr::null(), 1);
                        }
                    }
                    // no mousemove follows a click, so clear it by hand: a lit
                    // sun/moon button reads as "selected"
                    s.hover_btn = 0;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if h.btn == 9 || h.btn == 14 {
                    s.immersive = if h.btn == 14 { true } else { !s.immersive };
                    if s.immersive {
                        s.lrc_y = -(s.lrc_idx.max(0) as f32) * LYR_SLOT;
                    }
                    // no mousemove follows a click: drop the lit state by hand
                    s.hover_btn = 0;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if (10..=12).contains(&h.btn) {
                    drop(s);
                    unsafe {
                        match h.btn {
                            10 => { ShowWindow(wh, SW_MINIMIZE); }
                            11 => {
                                if IsZoomed(wh) != 0 { ShowWindow(wh, 9); }
                                else { ShowWindow(wh, 3); }
                            }
                            _ => { PostMessageW(wh, WM_CLOSE, 0, 0); }
                        }
                    }
                    return;
                }

                if h.btn == 20 {
                    drop(s);
                    add_folder(&cb_state, wh, ch);
                    return;
                }
                if h.btn == 22 {
                    drop(s);
                    rescan_library(&cb_state, ch);
                    return;
                }
                if let Some(i) = h.folder {
                    if i < s.cfg.folders.len() {
                        s.cfg.folders.remove(i);
                        s.cfg.save();
                    }
                    drop(s);
                    reload_library(&cb_state, &cb_audio, ch);
                    return;
                }
                if h.btn == 17 {
                    if let Some(cur) = s.current {
                        s.toggle_like(cur);
                    }
                    // the row hearts live in the main panel, so repaint both
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if let Some(li) = h.letter {
                    let grid = s.view == View::Library && s.mode == Mode::Grid;
                    let view = s.view;
                    az_jump(&mut s, &l, view, grid, li);
                    redraw_main = true;
                } else if h.btn == 28 {
                    s.cfg.folders_open = !s.cfg.folders_open;
                    s.cfg.save();
                    redraw_main = true;
                    // the sidebar sits left of main_panel, so invalidating main
                    // never repaints it - that is why folding seemed one-way
                    redraw_side = true;
                } else if let Some(fi) = h.nav_folder {
                    let groups = s.folder_groups();
                    if let Some((dir, _, _)) = groups.get(fi) {
                        let dir = dir.clone();
                        let next = if s.folder_filter.as_deref() == Some(dir.as_str()) {
                            None // clicking the active folder clears the filter
                        } else {
                            Some(dir)
                        };
                        s.clear_search();
                        s.set_folder_filter(next);
                        s.set_view(View::Library);
                    }
                    redraw_main = true;
                    redraw_side = true;
                } else if h.btn == 25 {
                    // mode switch only: never interrupts what is playing
                    s.toggle_play_mode();
                    redraw_main = true;
                } else if h.btn == 27 {
                    // play-all for the visible list, in the mode shown on screen
                    let first = s.play_all();
                    drop(s);
                    if let Some(ti) = first {
                        play_at(&cb_state, &cb_audio, ti);
                    }
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if h.btn == 29 {
                    locate_current(&mut s, &l);
                    redraw_main = true;
                } else if s.menu_open {
                    match h.menu {
                        Some(i) => s.set_sort(SortKey::all()[i]),
                        None => s.menu_open = false,
                    }
                    redraw_main = true;
                } else if h.btn == 7 {
                    s.menu_open = true;
                    redraw_main = true;
                } else if h.btn == 6 {
                    let m = if s.mode == Mode::Grid { Mode::List } else { Mode::Grid };
                    s.set_mode(m);
                    redraw_main = true;
                } else if h.nav == 4 {
                    s.clear_search(); s.set_view(View::Settings);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 1 {
                    // 本地音乐 is "home": drop the folder filter as well
                    s.clear_search();
                    s.set_folder_filter(None);
                    s.set_view(View::Library);
                    redraw_main = true;
                    redraw_side = true;
                }
                else if h.nav == 2 {
                    s.clear_search(); s.set_view(View::Recent);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 3 {
                    s.clear_search(); s.set_view(View::AllSongs);
                    redraw_main = true; redraw_side = true;
                }
                else if h.btn == 1 {
                    let p = !cb_audio.shared.playing.load(Ordering::Relaxed);
                    cb_audio.shared.playing.store(p, Ordering::Relaxed);
                    redraw_bar = true;
                } else if h.btn == 2 || h.btn == 3 {
                    let target = step_track(&mut s, h.btn == 3);
                    if let Some(t) = target {
                        drop(s);
                        play_at(&cb_state, &cb_audio, t);
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        return;
                    }
                } else if h.btn == 4 {
                    if let View::Album(ai) = s.view {
                        if let Some(&ti) = s.albums.get(ai).and_then(|a| a.tracks.first()) {
                            drop(s);
                            play_at(&cb_state, &cb_audio, ti);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                    }
                } else if h.btn == 5 {
                    match s.album_of_current() {
                        Some(ai) if s.view != View::Album(ai) => s.set_view(View::Album(ai)),
                        _ => s.set_view(View::Library),
                    }
                    redraw_main = true;
                } else {
                    let (vx, vy, vw, vh) = l.volume();
                    let bx = l.main_x + 12.0;
                    let by = l.main_y + 26.0;
                    if x >= vx - 20.0 && x <= vx + vw + 10.0 && y >= vy - 12.0 && y <= vy + vh + 12.0 {
                        let vol = ((x - vx) / vw).clamp(0.0, 1.0);
                        cb_audio.shared.set_volume(vol);
                        s.cfg.volume = vol;
                        s.cfg.save();
                        redraw_bar = true;
                    } else if let Some(ci) = h.card {
                        s.set_view(View::Album(ci));
                        redraw_main = true;
                    } else if let Some(hi) = h.heart {
                        let target = if s.search_query.is_empty() {
                            s.order.get(hi).copied()
                        } else {
                            s.search_results().get(hi).copied()
                        };
                        if let Some(ti) = target {
                            s.toggle_like(ti);
                            redraw_main = true;
                            redraw_bar = true;
                        }
                    } else if let Some(ri) = h.row {
                        let target = s.visible_tracks().get(ri).copied();
                        if let Some(ti) = target {
                            let now = now_ms();
                            let window = unsafe { GetDoubleClickTime() } as u64;
                            let dbl = s.last_click
                                .map_or(false, |(t, ms)| t == ti
                                    && now.saturating_sub(ms) <= window);
                            s.selected = Some(ti);
                            if dbl {
                                s.last_click = None;
                                drop(s);
                                play_at(&cb_state, &cb_audio, ti);
                                unsafe { InvalidateRect(ch, ptr::null(), 0); }
                                return;
                            }
                            s.last_click = Some((ti, now));
                            redraw_main = true;
                        }
                    } else if matches!(s.view, View::Album(_))
                        && ((x - bx) * (x - bx) + (y - by) * (y - by)).sqrt() < 20.0 {
                        s.set_view(View::Library);
                        redraw_main = true;
                    }
                }
                drop(s);
                unsafe {
                    if redraw_main { InvalidateRect(ch, &l.main_panel(), 0); }
                    if redraw_bar { InvalidateRect(ch, &l.bar_panel(), 0); }
                    if redraw_side { InvalidateRect(ch, &l.side_panel(), 0); }
                }
            }
            nwg::Event::OnFileDrop if handle == window_handle || handle == canvas_handle => {
                let paths = data.on_file_drop().files();
                let added = add_paths(&cb_state, &paths);
                {
                    // a dropped folder is an added folder: remember it
                    let mut s = cb_state.borrow_mut();
                    let mut dirty = false;
                    for p in &paths {
                        if Path::new(p).is_dir()
                            && !s.cfg.folders.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                            s.cfg.folders.push(p.clone());
                            dirty = true;
                        }
                    }
                    if dirty {
                        s.cfg.save();
                    }
                }
                if added > 0 && cb_state.borrow().current.is_none() {
                    play_at(&cb_state, &cb_audio, 0);
                }
                unsafe { InvalidateRect(ch, ptr::null(), 0); }
            }
            nwg::Event::OnKeyPress if handle == canvas_handle || handle == window_handle => {
                match data.on_key() {
                    0x20 => {
                        let p = !cb_audio.shared.playing.load(Ordering::Relaxed);
                        cb_audio.shared.playing.store(p, Ordering::Relaxed);
                        let (cw, chh) = client_size(ch);
                        let l = Layout::new(cw as f32, chh as f32);
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                    }
                    0x1B => {
                        let mut s = cb_state.borrow_mut();
                        if !s.search_query.is_empty() || !s.search_input.is_empty() {
                            // escape means "leave the results" before anything else
                            s.clear_search();
                            unsafe { edit_set_text(""); }
                        } else if s.immersive {
                            s.immersive = false;
                        } else {
                            s.set_view(View::Library);
                        }
                        drop(s);
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                    0x25 | 0x27 => {
                        let target = {
                            let mut s = cb_state.borrow_mut();
                            step_track(&mut s, data.on_key() == 0x27)
                        };
                        if let Some(t) = target {
                            play_at(&cb_state, &cb_audio, t);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        }
                    }
                    _ => {}
                }
            }
            nwg::Event::OnResize | nwg::Event::OnWindowMaximize if handle == window_handle => {
                let (w, h) = client_size(wh);
                unsafe {
                    SetWindowPos(ch, ptr::null_mut(), 0, 0, w as i32, h as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE);
                    edit_place(&Layout::new(w as f32, h as f32));
                    InvalidateRect(ch, ptr::null(), 0);
                }
            }
            nwg::Event::OnWindowClose if handle == window_handle => {
                let mut s = cb_state.borrow_mut();
                // a maximised window reports the maximised rect; keep the last
                // normal box so un-maximising after a restart lands where it did
                let zoomed = unsafe { IsZoomed(wh) } != 0;
                let iconic = unsafe { IsIconic(wh) } != 0;
                // a minimised window reports -32000,-32000; never store that
                if !zoomed && !iconic {
                    if let Some(b) = unsafe { window_box(wh) } {
                        s.cfg.window = Some(b);
                    }
                }
                s.cfg.maximized = zoomed;
                s.cfg.save();
                drop(s);
                nwg::stop_thread_dispatch();
            }
            _ => {}
        }
    });

    // geometry last: the resize handler is bound by now, so the canvas follows
    // the restored window instead of keeping its construction size
    unsafe {
        if let Some(b) = start_box {
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let w = b.w.clamp(720, sw.max(720));
            let h = b.h.clamp(560, sh.max(560));
            let x = b.x.clamp(-8, (sw - 120).max(-8));
            let y = b.y.clamp(-8, (sh - 120).max(-8));
            SetWindowPos(wh, ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if start_max {
            ShowWindow(wh, SW_MAXIMIZE);
        }
    }

    nwg::dispatch_thread_events();
    state.borrow_mut().dispose_all();
    unsafe {
        back.borrow_mut().release();
        chrome.borrow_mut().release();
        imm.borrow_mut().release();
        GdiplusShutdown(token);
    }
}