//! 入口：GDI+ 启动、窗口与 WNDPROC、搜索框子控件、事件循环。
//! 绘制委托给 `render` / `ui`，业务委托给 `app`，状态在 `state`。
pub(crate) mod anim;
pub(crate) mod app;
pub(crate) mod audio;
mod config;
pub(crate) mod mem;
pub(crate) mod flac;
pub(crate) mod layout;
pub(crate) mod lyrics;
pub(crate) mod pinyin;
pub(crate) mod render;
pub(crate) mod scan;
pub(crate) mod scan_cache;
pub(crate) mod state;
pub(crate) mod theme;
pub(crate) mod tray;
pub(crate) mod ui;
use native_windows_gui as nwg;
use std::cell::RefCell;

use std::path::Path;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use winapi::ctypes::c_void;
use winapi::shared::minwindef::{LPARAM, LRESULT, UINT, WPARAM};
use winapi::shared::windef::{HBRUSH, HDC, HGDIOBJ, HWND, POINT, RECT};
use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use winapi::um::shellapi::DragAcceptFiles;
use winapi::um::winuser::{ReleaseCapture, SetCapture, ShowWindow};
use winapi::um::wingdi::{BitBlt, CreateSolidBrush, DeleteObject, SetBkColor, SetTextColor, SRCCOPY};
use winapi::um::winuser::{CallWindowProcW, GetClientRect, GetCursorPos, GetMonitorInfoW, GetSystemMetrics, MonitorFromWindow, PostMessageW, MONITORINFO, MONITOR_DEFAULTTONEAREST, InvalidateRect, IsIconic, IsZoomed, FillRect, LoadImageW, ScreenToClient, SendMessageW, SetClassLongPtrW, SetWindowLongPtrW, GetWindowLongPtrW, SetWindowPos, GCLP_HBRBACKGROUND, GCLP_HICON, GCLP_HICONSM, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SM_CYICON, SM_CYSMICON, SWP_NOACTIVATE, SWP_NOZORDER, SWP_NOMOVE, SWP_NOSIZE, WM_SETICON, WS_EX_ACCEPTFILES, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTCAPTION, SetTimer, KillTimer, WM_TIMER, WM_KEYDOWN, WM_SETFONT, WM_COMMAND, WM_CTLCOLOREDIT, WM_SETFOCUS, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_CTLCOLORSTATIC, CreateWindowExW, GetWindowTextW, SetWindowTextW, SetFocus, GetFocus, WS_CHILD, WS_VISIBLE, WS_CLIPSIBLINGS, WS_CLIPCHILDREN, ES_LEFT, ES_AUTOHSCROLL, ES_NOHIDESEL, TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE, WM_MOUSEMOVE, WM_MOUSELEAVE, WM_RBUTTONDOWN, WM_ACTIVATE, WA_INACTIVE, WM_SIZE, SIZE_MINIMIZED, HWND_TOP, GetDoubleClickTime, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HTTRANSPARENT, NCCALCSIZE_PARAMS, SW_MAXIMIZE, HWND_TOPMOST, HWND_NOTOPMOST, SW_HIDE, SW_SHOW, WM_CLOSE, WM_ERASEBKGND, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCPAINT, WM_NCLBUTTONDOWN, WS_CAPTION, GWL_STYLE, GWL_EXSTYLE, WS_EX_CLIENTEDGE, WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_EX_DLGMODALFRAME, GetKeyState, VK_CONTROL, VK_SHIFT};

// ---------------------------------------------------------------------------
// Frameless window plumbing
//
// The caption is stripped from the style but WS_THICKFRAME stays on, so DWM
// still draws the drop shadow and the resize frame. WM_NCCALCSIZE then tells
// Windows the client covers the whole window (minus the inflated frame when
// maximised, which is the bit that otherwise clips 8 px off every edge).
// ---------------------------------------------------------------------------
use crate::app::{add_folder, begin_scan, load_cached_tracks, now_ms, play_at, reload_library, rescan_library, scan_now, step_track, want_set, wide, window_box};
use crate::audio::start_audio;
use crate::render::cover::{CoverDone, CoverJob, cover_worker};
use crate::render::gfx::{GdipCreateFromHDC, GdipDeleteGraphics, GdiplusShutdown, GdiplusStartup, GpStartupInput, font_for};
use crate::layout::{Layout, LYR_SLOT};
use crate::lyrics::lyric_index;
use crate::render::{BackBuffer, client_size, paint_all, paint_panels};
use crate::state::{GridKind, Mode, PlayMode, SortKey, State, View};
use crate::theme::{c_page, c_text, is_dark, rgb, search_bg, set_dark};
use crate::ui::content::{az_jump, locate_current};
use crate::ui::immersive::ImmBg;
use crate::ui::hit_test;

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
/// 右键点击的客户区坐标，由 `canvas_proc` 写、paint 消费（和 EDIT_PENDING 同一套路：
/// 原始 wndproc 里不能借 State，只能先记下来）。
static RIGHT_CLICK: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// 弹窗队列行的双击判定：(槽位, 时间戳)，和主列表一样用系统双击时间
static QUEUE_LAST_CLICK: Mutex<Option<(usize, u64)>> = Mutex::new(None);

/// 歌单改名：借用搜索框那个真的 EDIT 子窗口（它有 caret / 选区 / 输入法）。
/// 改名前把搜索词备份到这里，结束后原样还回去。
static RENAME_ACTIVE: AtomicBool = AtomicBool::new(false);
static RENAME_TEXT: Mutex<Option<String>> = Mutex::new(None);
/// 0 = 没发生，1 = 提交，2 = 取消
static RENAME_DONE: AtomicU8 = AtomicU8::new(0);
static EDIT_SAVED: Mutex<Option<String>> = Mutex::new(None);

static mut EDIT_SHOWN: bool = true;

/// the pointer left the window / the app lost activation: hover has to be dropped
static HOVER_LEAVE: AtomicBool = AtomicBool::new(false);

/// true while the pointer sits on the search EDIT, whose moves the canvas never sees
pub(crate) static mut EDIT_HOVER: bool = false;

/// 指针在原生 EDIT 内部按下：canvas 收不到这一对消息，按下态要自己记
pub(crate) static mut EDIT_PRESSED: bool = false;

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

/// The search capsule draws its own focus ring. Focus and hover live in the
/// native EDIT child, so the canvas has to be told to repaint when they change.
unsafe fn edit_chrome_dirty() {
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
    // 改名期间 EDIT 摆在歌单标题上，别被 resize / 重绘搬回搜索框
    if RENAME_ACTIVE.load(Ordering::Relaxed) {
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

/// 弹窗队列行：返回 true 表示这一击构成双击（同一行、系统双击时间内）
fn queue_row_is_double(slot: usize) -> bool {
    let now = now_ms();
    let window = unsafe { GetDoubleClickTime() } as u64;
    let mut g = QUEUE_LAST_CLICK.lock().unwrap_or_else(|e| e.into_inner());
    let dbl = (*g).map_or(false, |(s, ms)| s == slot && now.saturating_sub(ms) <= window);
    *g = if dbl { None } else { Some((slot, now)) };
    dbl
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
            edit_chrome_dirty();
        }
    }
    if msg == WM_MOUSELEAVE {
        if EDIT_HOVER || EDIT_PRESSED {
            EDIT_HOVER = false;
            EDIT_PRESSED = false;
            edit_chrome_dirty();
        }
        return 0;
    }
    // focus / press feedback is painted by the canvas, not by the native EDIT
    if msg == WM_SETFOCUS || msg == WM_KILLFOCUS {
        edit_chrome_dirty();
    }
    if msg == WM_LBUTTONDOWN {
        EDIT_PRESSED = true;
        edit_chrome_dirty();
    }
    if msg == WM_KILLFOCUS && RENAME_ACTIVE.load(Ordering::Relaxed)
        && RENAME_DONE.load(Ordering::Relaxed) == 0 {
        // 点了别处：改名当提交处理（和主流播放器一致，不偷偷丢掉输入）
        let t = edit_text();
        *RENAME_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
        RENAME_DONE.store(1, Ordering::Relaxed);
        let cv = CANVAS_HWND as HWND;
        if !cv.is_null() {
            InvalidateRect(cv, ptr::null(), 0);
        }
    }
    if msg == WM_LBUTTONUP {
        if EDIT_PRESSED {
            EDIT_PRESSED = false;
            edit_chrome_dirty();
        }
    }
    if msg == WM_KEYDOWN {
        match w as i32 {
            0x1B => {
                if RENAME_ACTIVE.load(Ordering::Relaxed) {
                    // 改名中按 Esc = 放弃，不改名
                    RENAME_DONE.store(2, Ordering::Relaxed);
                    SetFocus(MAIN_HWND as HWND);
                    let cv = CANVAS_HWND as HWND;
                    if !cv.is_null() { InvalidateRect(cv, ptr::null(), 0); }
                    return 0;
                }
                let empty = wide("");
                SetWindowTextW(hwnd, empty.as_ptr());
                SetFocus(MAIN_HWND as HWND);
                return 0;
            }
            0x0D => {
                if RENAME_ACTIVE.load(Ordering::Relaxed) {
                    // 回车 = 提交；把 EDIT 里的名字交给下一个 paint
                    let t = edit_text();
                    *RENAME_TEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
                    RENAME_DONE.store(1, Ordering::Relaxed);
                    let cv = CANVAS_HWND as HWND;
                    if !cv.is_null() { InvalidateRect(cv, ptr::null(), 0); }
                }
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
    // 托盘 / 媒体键 / 「关闭到托盘」都先在这里截住：窗口过程拿不到 State，
    // 只把动作记进 tray::PENDING，再用 Notice 唤醒事件循环统一执行。
    if let Some(ret) = crate::tray::handle_message(hwnd, msg, w, l) {
        return ret;
    }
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
            // 迷你卡片没有标题栏：除了四个控件，整块客户区都能拖着走
            if MINI_MODE.load(Ordering::Relaxed) && !top && !bottom && !left && !right {
                let ml = Layout::new(r.right as f32, r.bottom as f32);
                if !crate::ui::mini::on_control(&ml, pt.x as f32, pt.y as f32) {
                    return HTCAPTION as LRESULT;
                }
            }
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

/// 声明进程支持高分屏，否则 Windows 会先把窗口渲染到低分辨率位图再拉伸，
/// 文字/图标/封面全部发糊。Per-Monitor V2 是本进程级的一次性设置；老系统
/// 没有该导出时退回 Win8.1 的 SetProcessDPIAware。动态取符号，不加 Cargo feature。
unsafe fn enable_dpi_awareness() {
    let user32 = LoadLibraryW(wide("user32.dll").as_ptr());
    if user32.is_null() {
        return;
    }
    let p = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr() as *const i8);
    if !p.is_null() {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = ((DPI_AWARENESS)-4)
        let set_ctx: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(p);
        if set_ctx(-4) != 0 {
            return;
        }
    }
    let p = GetProcAddress(user32, b"SetProcessDPIAware\0".as_ptr() as *const i8);
    if !p.is_null() {
        let set: unsafe extern "system" fn() -> i32 = std::mem::transmute(p);
        set();
    }
}

/// 迷你模式标记：窗口过程拿不到 State，用它决定客户区能否整体拖动
static MINI_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 切换迷你模式：进之前把当前窗口盒记进配置，缩成 340×120 的置顶卡片；
/// 退出时按记住的盒还原 —— 进过一次迷你模式不会让原来的窗口尺寸丢掉。
unsafe fn set_mini_mode(wh: HWND, ch: HWND, s: &mut State, on: bool) {
    if on {
        // 最大化状态下的 box 是最大化矩形，别覆盖掉用户真正的窗口尺寸
        if IsZoomed(wh) == 0 {
            if let Some(b) = window_box(wh) { s.cfg.window = Some(b); }
        }
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        SetWindowPos(wh, HWND_TOPMOST, sw - 356, sh - 180,
                     340, 120, SWP_NOACTIVATE);
    } else {
        let b = s.cfg.window.clone()
            .unwrap_or(config::WindowBox { x: 200, y: 120, w: 1080, h: 680 });
        SetWindowPos(wh, HWND_NOTOPMOST, b.x, b.y, b.w, b.h, SWP_NOACTIVATE);
    }
    s.mini = on;
    s.hover_btn = 0;
    MINI_MODE.store(on, Ordering::Relaxed);
    let (cw, chh) = client_size(wh);
    let l = Layout::new(cw as f32, chh as f32);
    SetWindowPos(ch, ptr::null_mut(), 0, 0, cw as i32, chh as i32,
                 SWP_NOZORDER | SWP_NOACTIVATE);
    // 搜索框是原生子窗口，不会跟着 mini 绘制消失，必须显式隐藏
    let e = EDIT_HWND as HWND;
    if !e.is_null() {
        ShowWindow(e, if on { SW_HIDE } else { SW_SHOW });
    }
    if !on { edit_place(&l); }
    InvalidateRect(ch, ptr::null(), 0);
}

/// 崩溃落盘：把 panic 信息与 backtrace 追加到 `%APPDATA%/RustPlayer/crash.log`。
///
/// 自绘窗口崩在 USER32/GDI 里时，控制台什么都没有（上次 0xC000041D 只能靠猜）。
/// hook 内部一律 `let _ =`，绝不能在崩溃路径上再 panic。
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write as _;
        let dir = config::Config::dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("crash.log");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let loc = info.location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "?".to_string());
        let body = format!(
            "==== {stamp} @ {loc} ====\n{msg}\nthread: {th:?}\n\n{bt}\n\n",
            msg = info.payload().downcast_ref::<&str>().copied()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "<非字符串 panic>".to_string()),
            th = std::thread::current().name().unwrap_or("main"),
            bt = std::backtrace::Backtrace::force_capture(),
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(body.as_bytes());
        }
    }));
}

fn main() {
    install_panic_hook();
    unsafe { enable_dpi_awareness(); }
    let input = GpStartupInput { version: 1, debug_event_callback: ptr::null_mut(),
        suppress_background_thread: 0, suppress_external_codecs: 0 };
    let mut token = 0usize;
    assert_eq!(unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) }, 0);

    // settings first: theme and volume have to be right before the first paint
    let cfg = config::Config::load();
    // 配色方案先落到位：主题一改，标题条 / 侧栏 / 底栏立刻是新配色
    crate::theme::set_scheme_by_id(&cfg.theme);
    set_dark(cfg.dark);
    let start_box = cfg.window;
    let start_max = cfg.maximized;

    // `_audio_out` 持有 cpal Stream：drop 即停止输出，所以必须活到 main 结束。
    let (audio_core, _audio_out) = start_audio();
    let audio = Arc::new(audio_core);
    audio.shared.set_volume(cfg.volume);

    // cover decoding lives on its own thread: a 1500px JPEG is 10-30 ms and the
    // grid would stutter while scrolling if that ran on the UI thread
    let (job_tx, job_rx) = channel::<CoverJob>();
    let (done_tx, done_rx) = channel::<CoverDone>();
    thread::spawn(move || cover_worker(job_rx, done_tx));

    let state = Rc::new(RefCell::new(State {
        tracks: Vec::new(), alive: Vec::new(), albums: Vec::new(), artists: Vec::new(), folders: Vec::new(), current: None,
        view: View::AllSongs, order: Vec::new(), recent: Vec::new(),
        rows: Vec::new(), row_y: Vec::new(), rows_h: 0.0, artist_groups: Vec::new(),
        grid_groups: Vec::new(), grid_slot_x: Vec::new(), grid_slot_y: Vec::new(),
        grid_head_y: Vec::new(),
        grid_total_h: 0.0, grid_cols: 0, grid_card_w: 0.0, grid_dirty: true,
        album_origin: View::AllSongs,
        mode: if cfg.view_mode == "grid" { Mode::Grid } else { Mode::List },
        sort: SortKey::Title, menu_open: false, hover_menu: None,
        hover_folder: None, hover_nav_folder: None,
        album_order: Vec::new(),
        az: [false; 27],
        scroll_grid: 0.0, scroll_list: 0.0,
        scroll_grid_t: 0.0, scroll_list_t: 0.0,
        scroll_fade: 0.0, scroll_hold: 0,
        hover_card: None, hover_row: None, hover_nav: 0, hover_btn: 0,
        hover_pl: None, renaming: None, ctx: None, hover_ctx: None, pressed_ctx: None,
        queue: Vec::new(), shuffle: Vec::new(), shuffle_pos: 0,
        play_mode: PlayMode::from_str(&cfg.play_mode),
        folder_filter: None,
        search_input: String::new(), search_query: String::new(), search_hits: Vec::new(),
        hover_letter: None, selected: None, last_click: None,
        close_ask: false, close_remember: false, mini: false, resume_ms: 0, card_scale: 1.0, card_scale_t: 1.0, bar_menu: false, hover_bar_menu: None,
        sel: std::collections::BTreeSet::new(), sel_anchor: None,
        vol_drag: false, vol_open: false, pressed_btn: 0, pressed_row: None, pressed_card: None,
        pressed_nav: 0, pressed_folder: None,
        prog_drag: false, prog_prev: None, list_view_h: 0.0,
        cfg,
        // 缓存组：可重建、不落盘（`Caches::default` 全零，`cover_gen/seq` 这里给 1）
        cache: crate::state::Caches { cover_gen: 1, seq: 1, ..Default::default() },
        lrc: Vec::new(), lrc_idx: -1,
        immersive: false, lrc_y: 0.0, anim: false,
        queue_open: false, queue_scroll: 0.0, queue_scroll_t: 0.0,
        queue_hover: None, queue_pressed: None, queue_selected: None,
        queue_drag: None, queue_drop: 0,
        scan: None, pending_scan: None, notice: None, settings_page: 0,
        anim_page_at: 0, anim_pop_at: 0,
        press_scale: 1.0, press_from: 1.0, press_at: 0, press_target: 1.0,
        card_from: 1.0, card_at: 0, card_last: 1.0,
        scroll_grid_from: 0.0, scroll_grid_at: 0, scroll_grid_last: 0.0,
        scroll_list_from: 0.0, scroll_list_at: 0, scroll_list_last: 0.0,
        queue_scroll_from: 0.0, queue_scroll_at: 0, queue_scroll_last: 0.0,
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
    // 托盘 + 全局媒体键。Notice 的发送端存在 thread_local 里，窗口过程用它唤醒事件循环。
    let mut tray_notice = nwg::Notice::default();
    if nwg::Notice::builder().parent(&window).build(&mut tray_notice).is_ok() {
        tray::set_notice(tray_notice.sender());
    }
    // 托盘建不起来时点 × 会正常退出（而不是藏起来找不到）
    let tray_ok = unsafe { tray::init(wh) };
    if !tray_ok {
        // 只提示、不阻止使用：关闭时降级为迷你窗（见 ACT_HIDE_FAILED）
        state.borrow_mut().notice =
            Some("系统托盘不可用（权限不匹配），关闭将改为迷你窗".to_string());
    }
    let (w, h) = client_size(wh);
    unsafe {
        SetWindowPos(ch, ptr::null_mut(), 0, 0, w as i32, h as i32,
            SWP_NOZORDER | SWP_NOACTIVATE);
        create_search_edit(wh);
        edit_place(&Layout::new(w as f32, h as f32));
    }

    let pending = Arc::new(AtomicUsize::new(0));
    let anim = Arc::new(AtomicBool::new(false));
    // Ticker: 播放时每拍刷底栏（40ms 一跳，肉眼连续），滚动/歌词动画时 16ms 整窗，
    // 其余情况只在有封面还在解码时叫醒主区。暂停且没有待解码封面就彻底睡。
    {
        let sh = audio.shared.clone();
        let win = wh as usize;
        let cv = ch as usize;
        let pend = pending.clone();
        let anim_t = anim.clone();
        thread::spawn(move || {
            let mut last_ms = u64::MAX;
            loop {
                let busy = anim_t.load(Ordering::Relaxed);
                thread::sleep(std::time::Duration::from_millis(if busy { 16 } else { 40 }));
                if unsafe { IsIconic(win as HWND) } != 0 { continue; }
                // 扫描中只脏标题条（进度文字 + 进度线），不碰列表，避免整帧空转
                if crate::scan::ACTIVE.load(Ordering::Relaxed) {
                    let (cw, chh) = client_size(win as HWND);
                    let l = Layout::new(cw as f32, chh as f32);
                    let r = l.title_panel();
                    unsafe { InvalidateRect(cv as HWND, &r, 0); }
                }
                if busy {
                    unsafe { InvalidateRect(cv as HWND, ptr::null(), 0); }
                    continue;
                }
                let waiting = pend.load(Ordering::Relaxed) > 0;
                let playing = sh.playing.load(Ordering::Relaxed);
                if !waiting && !playing { continue; }
                let (cw, chh) = client_size(win as HWND);
                let l = Layout::new(cw as f32, chh as f32);
                if waiting {
                    let r = l.main_panel();
                    unsafe { InvalidateRect(cv as HWND, &r, 0); }
                }
                if !playing { continue; }
                // 只脏底栏（84px 高），整帧 25Hz 是后台播放时空转的根源
                let ms = sh.elapsed_ms();
                if ms != last_ms {
                    last_ms = ms;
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
            if paths.is_empty() {
                // 正常启动：先用 scan.bin 秒填曲库，再后台校准（窗口不再等扫描）
                load_cached_tracks(&state);
                begin_scan(&state, &all);
            } else {
                // 命令行给了目录 / 文件：同步扫完，保证 start_index 能立刻播
                scan_now(&state, &audio, &all);
            }
            // 曲库就绪后才能把上次的队列路径映射回曲目下标
            state.borrow_mut().restore_queue();
            // 恢复态没有走 play_at，托盘提示要单独补一次
            if let Some(ti) = state.borrow().current {
                if let Some(t) = state.borrow().tracks.get(ti) {
                    let tip = if t.artist.is_empty() {
                        t.title.clone()
                    } else {
                        format!("{} - {}", t.artist, t.title)
                    };
                    unsafe { tray::set_tip(wh, &tip) };
                }
            }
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
    if !paths.is_empty() && state.borrow().alive_count() > 0 {
        let n = state.borrow().alive_count();
        play_at(&state, &audio, start_index.min(n - 1));
    }

    let canvas_handle = canvas.handle.clone();
    let window_handle = window.handle.clone();
    let cb_state = state.clone();
    let cb_audio = audio.clone();
    let back = Rc::new(RefCell::new(BackBuffer::default()));
    let cb_back = back.clone();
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
                // 最小化 / 隐藏到托盘时坚决不画：否则任何一次误触发的 Invalidate 都会
                // 立刻重建 5MB 后备缓冲，把紧凑模式释放的内存又占回去。
                if unsafe { IsIconic(wh) } != 0 || tray::is_hidden() {
                    paint.end_paint(&ps);
                    return;
                }
                // 曲目放完自动续播。必须趁没有 RefCell 借用的时刻做（play_at 内部要 borrow_mut），
                // 判据是「已播时间 >= 总长」而不是解码线程读到 EOF —— 后者会提前切掉曲尾。
                if cb_audio.shared.finished() {
                    let next = { step_track(&mut cb_state.borrow_mut(), true) };
                    if let Some(i) = next {
                        play_at(&cb_state, &cb_audio, i);
                    }
                }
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
                    // 后台扫描结果：纯内存合并，本帧就用新数据画。取到结果后
                    // 再排一次整帧重绘，避免增量路径只脏了标题条。
                    if let Some(out) = s.poll_scan() {
                        crate::app::apply_scan(&mut s, &cb_audio, out);
                        InvalidateRect(ch, ptr::null(), 0);
                    }
                    // 音频错误（拔设备 / 打不开设备）：报一次，成功起播时清除
                    let err = cb_audio.take_error();
                    if err != 0 {
                        s.notice = Some(match err {
                            crate::audio::ERR_NO_DEVICE => "未找到音频输出设备",
                            crate::audio::ERR_OPEN => "无法打开音频输出设备",
                            crate::audio::ERR_DECODE => "无法播放该文件（格式不支持或已损坏）",
                            _ => "音频输出中断，请检查播放设备",
                        }.to_string());
                        InvalidateRect(ch, ptr::null(), 0);
                    }
                    // 列表视口高度交给 State，`ensure_visible` 用它把当前行滚进视野
                    s.list_view_h = l.list_view_h(s.view);
                    // 右键：落在歌曲行上就弹菜单，落在别处就收起
                    if let Some((rx, ry)) = RIGHT_CLICK.lock()
                        .unwrap_or_else(|e| e.into_inner()).take()
                    {
                        let (x, y) = (rx as f32, ry as f32);
                        s.ctx = None;
                        s.menu_open = false;
                        let h = hit_test(&s, &l, x, y);
                        if let Some(r) = h.row {
                            if let Some(ti) = s.track_at_row(r) {
                                s.ctx = Some((ti, x, y));
                        // 右键菜单弹出的动画起点
                        s.anim_pop_at = crate::anim::now_ms();
                            }
                        }
                        s.hover_row = None;
                        s.hover_ctx = None;
                    }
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
                        s.pressed_card = None;
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                        s.queue_pressed = None;
                        s.queue_hover = None;
                    }
                    // 改名结束（回车 / Esc / 失焦）：先落盘名字，再把 EDIT 还给搜索框
                    let done = RENAME_DONE.swap(0, Ordering::Relaxed);
                    if done != 0 {
                        let pi = s.renaming.take();
                        if done == 1 {
                            if let (Some(pi), Some(t)) =
                                (pi, RENAME_TEXT.lock().unwrap_or_else(|e| e.into_inner()).take())
                            {
                                s.rename_playlist(pi, t.trim());
                            }
                        }
                        RENAME_ACTIVE.store(false, Ordering::Relaxed);
                        let saved = EDIT_SAVED.lock()
                            .unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
                        edit_set_text(&saved);
                        edit_place(&l);
                    }
                    if let Some(t) = edit_pending_take() {
                        // 改名期间 EDIT 里是歌单名，不能当搜索词吃进去
                        if RENAME_ACTIVE.load(Ordering::Relaxed) {
                            // 丢弃
                        } else if t != s.search_input {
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
                        // 与底栏同一口径（已播毫秒）。原先按 /44_100 算，在 44.1k 下
                        // 恰好是 2 倍速，歌词整体提前一倍。
                        s.lrc_idx = lyric_index(&s.lrc, cb_audio.shared.elapsed_ms());
                    }

                    // 先推进缓动，这一帧用的就是新位置；返回 true 说明还要继续叫醒 ticker
                    let busy = s.step_anim();

                    // 宫格排版要先算好：绘制 / 命中 / 封面预取读的是同一份
                    s.rebuild_grid(&l);
                    // what this frame wants on screen, then sync the cache
                    s.cache.want = want_set(&s, &l);
                    s.sync_covers(&cb_done, &cb_jobs);
                    cb_pending.store(s.cache.pending.len(), Ordering::Relaxed);

                    cb_anim.store(s.anim || busy, Ordering::Relaxed);
                    let mut imm = cb_imm.borrow_mut();
                    let d = &ps.rcPaint;
                    // 队列弹窗跨底栏与内容区，增量分区重绘会留下残影，打开时走整帧。
                    // 关闭确认框同理：遮罩覆盖全窗，局部重绘会把它擦掉一半。
                    // 弹层都会越过底栏/主区边界，打开时一律整帧重绘，否则局部路径会把它擦掉一半
                    let full = recreated || stale || s.menu_open || s.queue_open || s.close_ask
                        || s.bar_menu || s.mini
                        || (d.left <= 0 && d.top <= 0
                            && d.right >= cw as i32 && d.bottom >= chh as i32);
                    if full {
                        paint_all(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut imm);
                        BitBlt(ps.hdc, 0, 0, cw as i32, chh as i32, bb.dc, 0, 0, SRCCOPY);
                    } else {
                        let r = paint_panels(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut imm, d);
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
                // 队列弹窗打开且指针在其上时，滚轮只滚队列
                if s.queue_open {
                    let mut pt: POINT = unsafe { std::mem::zeroed() };
                    unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
                    if crate::ui::queue::inside(&l, pt.x as f32, pt.y as f32) {
                        let n = s.queue_view().len();
                        let max = (n as f32 * l.queue_row_h() - l.queue_list_h()).max(0.0);
                        s.wheel_queue(-step * 48.0, max);
                        drop(s);
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        return;
                    }
                }
                let searching = !s.search_query.is_empty();
                if searching {
                    let n = s.search_results().len();
                    let max = (n as f32 * l.row_h - l.list_view_h(View::Library)).max(0.0);
                    s.wheel_list(-step * 64.0, max);
                } else if s.view == View::Settings {
                    // 文件夹多了要能滚：以前 `take(8)` 之后多出来的静默不可达
                    let n = s.cfg.folders.len();
                    let max = l.settings_max_scroll(n);
                    s.wheel_list(-step * 64.0, max);
                } else if s.view == View::Artists || s.view == View::Playlists {
                    let n = if s.view == View::Artists {
                        s.artists.len()
                    } else {
                        s.cfg.playlists.len()
                    };
                    s.wheel_list(-step * 64.0, l.pl_max_scroll(n));
                } else if s.uses_grid() {
                    // 装到目标值上，画面由 step_anim 追过去：跟手但不生硬
                    let gmax = s.grid_max_scroll(&l);
                    s.wheel_grid(-step * 78.0, gmax);
                } else if s.view == View::Albums {
                    // 专辑总览的列表走 album_order，order 在这里是空的；
                    // 用 order 算上限会得到 0，滚轮就像坏了
                    let content = s.album_order.len() as f32 * l.row_h;
                    let max = (content - l.list_view_h(View::Albums)).max(0.0);
                    s.wheel_list(-step * 64.0, max);
                } else {
                    // 队列页滚动上限也走 queue_display()，与专用绘制/命中一致
                    let content = if s.view == View::Queue {
                        s.queue_display().len() as f32 * l.row_h
                    } else {
                        s.rows_h
                    };
                    let max = (content - l.list_view_h(s.view)).max(0.0);
                    s.wheel_list(-step * 64.0, max);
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
                    if s.prog_drag {
                        let (px, _, pw, _) = l.progress();
                        let p = if pw > 4.0 { ((x - px) / pw).clamp(0.0, 1.0) } else { 0.0 };
                        s.prog_prev = Some(p);
                        let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
                        // 歌词跟着预览走，拖到哪句就显示哪句
                        let ms = (p * total as f32) as u64 * 1000;
                        let idx = lyric_index(&s.lrc, ms);
                        s.lrc_idx = idx;
                        drop(s);
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                        return;
                    }
                    if s.queue_drag.is_some() {
                        // 队列行拖拽：只更新落点，松手才真正重排
                        let n = s.queue_display().len();
                        let top = l.queue_list_top();
                        let row_h = l.queue_row_h();
                        let max = s.queue_max_scroll(&l);
                        let scroll = s.queue_scroll.clamp(0.0, max);
                        let t = (((y - top + scroll) / row_h).round() as i32)
                            .clamp(0, n as i32) as usize;
                        let changed = s.queue_drop != t;
                        s.queue_drop = t;
                        drop(s);
                        if changed {
                            unsafe { InvalidateRect(ch, &l.queue_rect(), 0); }
                        }
                        return;
                    }
                    if s.vol_drag {
                        // 竖向滑轨：底 = 0，顶 = 1
                        let (_, ty, _, th) = l.volume(true);
                        let v = if th > 1.0 { (1.0 - (y - ty) / th).clamp(0.0, 1.0) } else { 0.0 };
                        s.cfg.volume = v;
                        drop(s);
                        let now = now_ms();
                        let due = unsafe { now.saturating_sub(VOL_LAST_MS) >= 30 };
                        if due {
                            unsafe { VOL_LAST_MS = now; }
                            cb_audio.shared.set_volume(v);
                        }
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        return;
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let menu_hover = if s.menu_open { h.menu } else { None };
                // 右键菜单开着时只跟踪菜单项，底下的行不再高亮
                let ctx_hover = match crate::ui::ctx::hit(&s, &l, x, y) {
                    Some(crate::ui::ctx::CtxHit::Item(i)) => Some(i),
                    _ => None,
                };
                // 歌单总览的行 hover 存在 hover_pl（行号含义与歌曲行不同）
                let pl_hover = if s.view == View::Playlists { h.row } else { None };
                let changed = s.hover_nav != h.nav || s.hover_btn != h.btn
                    || s.hover_card != h.card || s.hover_row != h.row
                    || s.hover_menu != menu_hover || s.hover_folder != h.folder
                    || s.hover_nav_folder != h.nav_folder || s.hover_letter != h.letter
                    || s.hover_pl != pl_hover || s.hover_ctx != ctx_hover
                    || s.queue_hover != h.queue_row;
                s.queue_hover = h.queue_row;
                s.hover_ctx = ctx_hover;
                s.hover_nav = h.nav;
                s.hover_btn = h.btn;
                // 「更多」菜单三项复用 btn 40–42，反推成悬停下标
                s.hover_bar_menu = if (40..=42).contains(&h.btn) { Some((h.btn - 40) as usize) } else { None };
                s.hover_card = h.card;
                // 悬停到卡片就放大到 1.025，离开还原（由 step_anim 缓动）
                s.card_scale_t = if h.card.is_some() { 1.025 } else { 1.0 };
                s.hover_row = h.row;
                s.hover_pl = pl_hover;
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
                // 菜单开着时不进入任何拖拽（音量/进度/队列行），点哪都交给松手那一步
                if cb_state.borrow().ctx.is_some() { return; }
                // 音量浮层展开时：竖向滑轨上按下即开始拖拽
                if cb_state.borrow().vol_open {
                    let (tx, ty, tw, th) = l.volume(true);
                    let (x, y) = (pt.x as f32, pt.y as f32);
                    if th > 1.0 && x >= tx - 16.0 && x <= tx + tw + 16.0
                        && y >= ty - 14.0 && y <= ty + th + 14.0 {
                        let v = (1.0 - (y - ty) / th).clamp(0.0, 1.0);
                        {
                            let mut s = cb_state.borrow_mut();
                            s.vol_drag = true;
                            s.cfg.volume = v;
                        }
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            SetCapture(ch);
                            VOL_LAST_MS = now_ms();
                            InvalidateRect(ch, ptr::null(), 0);
                        }
                        return;
                    }
                }
                // 底栏进度条：按下即进入拖拽。拖动期间只更新预览位置，松手才真的 seek。
                {
                    let (px, py, pw, ph) = l.progress();
                    let (x, y) = (pt.x as f32, pt.y as f32);
                    let dragging = { let s = cb_state.borrow(); !s.immersive && s.current.is_some() };
                    if dragging && pw > 4.0
                        && x >= px - 8.0 && x <= px + pw + 8.0
                        && y >= py - 12.0 && y <= py + ph + 12.0 {
                        let p = ((x - px) / pw).clamp(0.0, 1.0);
                        {
                            let mut s = cb_state.borrow_mut();
                            s.prog_drag = true;
                            s.prog_prev = Some(p);
                        }
                        unsafe {
                            SetCapture(ch);
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                let (drag, pressed, dragged_row) = {
                    let mut s = cb_state.borrow_mut();
                    let h = hit_test(&s, &l, pt.x as f32, pt.y as f32);
                    if h.btn == 13 {
                        (true, 0u8, None)
                    } else {
                        s.pressed_btn = h.btn;
                        s.pressed_row = h.row;
                        s.pressed_card = h.card;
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
            nwg::Event::OnMousePress(nwg::MousePressEvent::MousePressLeftUp)
                if handle == canvas_handle => {
                let (cw, chh) = client_size(ch);
                let l = Layout::new(cw as f32, chh as f32);
                let mut pt: POINT = unsafe { std::mem::zeroed() };
                unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
                let (x, y) = (pt.x as f32, pt.y as f32);
                {
                    // 松手才 seek：拖动过程中不解码，避免每像素都重开一次 FLAC
                    let dragging = { cb_state.borrow().prog_drag };
                    if dragging {
                        let (total, p) = {
                            let mut s = cb_state.borrow_mut();
                            s.prog_drag = false;
                            let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
                            (total, s.prog_prev.take().unwrap_or(0.0))
                        };
                        if total > 0 {
                            cb_audio.shared.seek((p * total as f32) as u64 * 1000);
                        }
                        unsafe {
                            ReleaseCapture();
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                {
                    let mut s = cb_state.borrow_mut();
                    if s.vol_drag {
                        s.vol_drag = false;
                        let (_, ty, _, th) = l.volume(true);
                        let v = if th > 1.0 { (1.0 - (y - ty) / th).clamp(0.0, 1.0) } else { s.cfg.volume };
                        s.cfg.volume = v;
                        s.cfg.save();
                        drop(s);
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            ReleaseCapture();
                            InvalidateRect(ch, ptr::null(), 0);
                        }
                        return;
                    }
                }
                {
                    // 队列拖拽松手：重排 + 清状态；原地松手等于单击，继续走下面的选中/双击逻辑
                    let mut s = cb_state.borrow_mut();
                    if let Some(from) = s.queue_drag {
                        let to = s.queue_drop;
                        let moved = to != from && to != from + 1;
                        s.queue_drag = None;
                        s.queue_pressed = None;
                        if moved {
                            s.move_queue(from, to);
                        }
                        drop(s);
                        unsafe {
                            ReleaseCapture();
                            InvalidateRect(ch, &l.queue_rect(), 0);
                        }
                        if moved {
                            return;
                        }                    }
                }
                {
                    let mut s = cb_state.borrow_mut();
                    if s.pressed_btn != 0 || s.pressed_row.is_some() || s.pressed_card.is_some()
                        || s.pressed_nav != 0 || s.pressed_folder.is_some()
                        || s.queue_pressed.is_some() {
                        s.pressed_btn = 0;
                        s.pressed_row = None;
                        s.pressed_card = None;
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                        s.queue_pressed = None;
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let mut redraw_main = false;
                let mut redraw_bar = false;
                let mut redraw_side = false;
                // 需要放歌的动作记在这里，等借来的 State 还回去之后再播
                let mut play_now: Option<usize> = None;
                // 恢复态下第一次点播放：先记下要起播的位置，等 s 释放后再动音频
                let mut resume_play: Option<(usize, u64)> = None;

                // 右键菜单：命中在 hit_test 最前面，所以这里必须先于所有控件判断
                if s.ctx.is_some() {
                    let ti = s.ctx.map(|c| c.0);
                    match h.btn {
                        50 => {
                            s.ctx = None;
                            s.hover_ctx = None;
                            drop(s);
                            if let Some(ti) = ti {
                                play_at(&cb_state, &cb_audio, ti);
                            }
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        51 => {
                            if let Some(ti) = ti { s.insert_next(ti); }
                        }
                        52 => {
                            if let Some(ti) = ti {
                                let t = s.tracks.get(ti).map(|t| t.title.clone()).unwrap_or_default();
                                unsafe { crate::ui::ctx::copy_text(&t); }
                            }
                        }
                        _ => {}
                    }
                    s.ctx = None;
                    s.hover_ctx = None;
                    s.pressed_ctx = None;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }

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

                // 沉浸页：点进度条按比例跳，点歌词行跳到该句
                if s.immersive && (h.btn == 38 || h.btn == 39) {
                    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
                    let ms = if h.btn == 39 {
                        h.row.and_then(|i| s.lrc.get(i)).map(|(t, _)| *t)
                    } else {
                        h.prog.filter(|_| total > 0)
                            .map(|p| (p * total as f32) as u64 * 1000)
                    };
                    if let Some(ms) = ms {
                        let idx = lyric_index(&s.lrc, ms);
                        s.lrc_idx = idx;
                        // 歌词列立即对齐到该句，而不是从上一次的位置慢慢滚过去
                        s.lrc_y = -(idx.max(0) as f32) * LYR_SLOT;
                        s.anim = false;
                    }
                    drop(s);
                    if let Some(ms) = ms { cb_audio.shared.seek(ms); }
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }

                // 设置根页 → 子页面（17 扫描音乐 / 18 主题 / 19 播放 / 21 关闭窗口）
                if h.btn == 17 || h.btn == 18 || h.btn == 19 || h.btn == 21 {
                    s.settings_page = match h.btn { 17 => 1, 18 => 2, 19 => 3, _ => 4 };
                    s.scroll_list = 0.0;
                    s.scroll_list_t = 0.0;
                    // 子页面也是一次页面过渡：淡入动画重新起算
                    s.anim_page_at = crate::anim::now_ms();
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                // 子页面左上角返回：回到设置根列表
                if h.btn == 23 {
                    s.settings_page = 0;
                    s.anim_page_at = crate::anim::now_ms();
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                // 配色方案：走 Hit.scheme（**不占 btn id**——上次 24..29 撞了
                // 26 搜索框 / 28 文件夹折叠 / 29 定位，点侧栏文件夹会变成切主题）
                if let Some(i) = h.scheme {
                    crate::theme::set_scheme(i);
                    s.cfg.theme = crate::theme::scheme().id.to_string();
                    s.cfg.save();
                    // 背景渐变混的是页面色，换主题后要重算
                    s.refresh_bg();
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if h.btn == 8 {
                    let dark = !is_dark();
                    set_dark(dark);
                    unsafe { set_dwm_border(wh); }
                    s.cfg.dark = dark;
                    // 深浅主题的混色比例不同（0.13 vs 0.20），背景渐变要跟着重算
                    s.refresh_bg();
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
                if h.btn == 9 || h.btn == 14 || h.btn == 37 {
                    // 9/14 标题栏与封面，37 底栏纯净按钮：都切沉浸歌词页
                    s.immersive = if h.btn == 14 { true } else { !s.immersive };
                    if s.immersive { s.queue_open = false; }
                    if s.immersive {
                        s.lrc_y = -(s.lrc_idx.max(0) as f32) * LYR_SLOT;
                    }
                    // no mousemove follows a click: drop the lit state by hand
                    s.hover_btn = 0;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if h.btn == 66 {
                    // 音量均衡开关：立即对当前曲目生效，不必等下一首
                    s.cfg.replay_gain = !s.cfg.replay_gain;
                    s.cfg.save();
                    let on = s.cfg.replay_gain;
                    let db = s.current.and_then(|i| s.tracks.get(i))
                        .map(|t| t.gain).unwrap_or(0.0);
                    let rg = if on && db != 0.0 { 10f32.powf(db / 20.0).min(1.0) } else { 1.0 };
                    drop(s);
                    cb_audio.shared.set_rg(rg);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if (56..=58).contains(&h.btn) {
                    // 设置页「关闭窗口时」：0 询问 / 1 最小化到托盘 / 2 直接退出
                    let want = (h.btn - 56) as u8;
                    if s.cfg.close_action != want {
                        s.cfg.close_action = want;
                        s.cfg.save();
                    }
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if (80..=83).contains(&h.btn) {
                    // 迷你模式四个键：播放暂停 / 上一首 / 下一首 / 还原
                    match h.btn {
                        ui::mini::BTN_PLAY => {
                            drop(s);
                            app::toggle_play(&cb_state, &cb_audio);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        }
                        ui::mini::BTN_PREV | ui::mini::BTN_NEXT => {
                            let fwd = h.btn == ui::mini::BTN_NEXT;
                            let target = step_track(&mut s, fwd);
                            drop(s);
                            if let Some(t) = target {
                                play_at(&cb_state, &cb_audio, t);
                            }
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        }
                        _ => {
                            // 还原：按进迷你模式前记住的窗口盒恢复
                            unsafe { set_mini_mode(wh, ch, &mut s, false); }
                        }
                    }
                    return;
                }
                if (70..=73).contains(&h.btn) {
                    // 关闭确认框：最小化到托盘 / 退出 / 勾选"记住" / 点外部取消
                    match h.btn {
                        70 => {
                            if s.close_remember { s.cfg.close_action = 1; s.cfg.save(); }
                            s.close_ask = false;
                            drop(s);
                            unsafe { PostMessageW(wh, tray::WM_HIDE_TRAY, 0, 0); }
                        }
                        71 => {
                            if s.close_remember { s.cfg.close_action = 2; s.cfg.save(); }
                            s.close_ask = false;
                            drop(s);
                            unsafe {
                                tray::allow_quit();
                                PostMessageW(wh, WM_CLOSE, 0, 0);
                            }
                        }
                        73 => {
                            // 点卡片外 = 取消：弹窗必须永远能关掉
                            s.close_ask = false;
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        }
                        _ => {
                            s.close_remember = !s.close_remember;
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        }
                    }
                    return;
                }
                if h.btn == 47 {
                    // 沉浸页左上向下箭头：退出沉浸，回到进入前的页面
                    s.immersive = false;
                    s.hover_btn = 0;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if (10..=12).contains(&h.btn) {
                    let action = h.btn;
                    let pref = s.cfg.close_action;
                    // 关闭且还没记住选择 → 弹确认框
                    if action == 12 && pref == 0 {
                        s.close_ask = true;
                        s.close_remember = false;
                        s.hover_btn = 0;
                        drop(s);
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                        return;
                    }
                    // 最小化 = 隐藏到托盘（与主流播放器一致）；关闭按记住的选择走
                    let hide = action == 10 || (action == 12 && pref == 1);
                    s.hover_btn = 0;
                    drop(s);
                    unsafe {
                        if action == 11 {
                            if IsZoomed(wh) != 0 { ShowWindow(wh, 9); }
                            else { ShowWindow(wh, 3); }
                            InvalidateRect(ch, ptr::null(), 0);
                        } else if hide {
                            PostMessageW(wh, tray::WM_HIDE_TRAY, 0, 0);
                        } else {
                            tray::allow_quit();
                            PostMessageW(wh, WM_CLOSE, 0, 0);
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
                    // 扫描中这个键就是"取消"，扫完才恢复成"重新扫描"
                    let scanning = s.scan_running();
                    drop(s);
                    if scanning {
                        cb_state.borrow_mut().cancel_scan();
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    } else {
                        rescan_library(&cb_state, ch);
                    }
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
                if let Some(li) = h.letter {
                    az_jump(&mut s, &l, li);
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
                } else if (60..=62).contains(&h.btn) {
                    // 多选浮动条：下一首播放 / 加入队列 / 取消（收藏已移除）
                    let tracks = s.sel_tracks();
                    match h.btn {
                        60 => {
                            // 倒序插入，最终顺序与列表一致（每一首都被插到 current 之后）
                            for &t in tracks.iter().rev() { s.insert_next(t); }
                        }
                        61 => {
                            for &t in &tracks {
                                if !s.queue.contains(&t) { s.queue.push(t); }
                            }
                        }
                        _ => {}
                    }
                    s.sel_clear();
                    redraw_main = true; redraw_side = true; redraw_bar = true;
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
                    // 排序下拉弹出的动画起点
                    s.anim_pop_at = crate::anim::now_ms();
                    redraw_main = true;
                } else if h.btn == 6 {
                    let m = if s.mode == Mode::Grid { Mode::List } else { Mode::Grid };
                    s.set_mode(m);
                    redraw_main = true;
                } else if h.btn == 30 {
                    // 专辑页返回：回到进来时的那个列表（本地音乐/专辑/我喜欢…）
                    let back = s.album_origin;
                    s.set_view(back);
                    redraw_main = true; redraw_side = true;
                } else if h.nav == 6 {
                    s.clear_search();
                    s.set_view(View::Playlists);
                    s.scroll_list = 0.0; s.scroll_list_t = 0.0;
                    redraw_main = true; redraw_side = true;
                } else if h.nav == 8 {
                    s.clear_search(); s.set_view(View::Settings);
                    // 设置页的文件夹列表是自己的滚动区，进来从头看
                    s.scroll_list = 0.0; s.scroll_list_t = 0.0;
                    redraw_main = true; redraw_side = true;
                } else if h.nav == 7 {
                    // 侧栏「播放队列」= 独立整页。数据与右下角弹窗同源（queue_display），
                    // 但界面保留；进页面时收起弹窗，避免两层队列叠在一起。
                    // 队列与视图解耦后，这里清不清搜索词都不影响待播顺序
                    s.queue_open = false;
                    s.set_view(View::Queue);
                    redraw_main = true; redraw_bar = true; redraw_side = true;
                }
                else if h.nav == 1 {
                    // 侧栏第一项：全部歌曲，同时清掉文件夹筛选
                    s.clear_search();
                    s.set_folder_filter(None);
                    s.set_view(View::AllSongs);
                    redraw_main = true;
                    redraw_side = true;
                }
                else if h.nav == 2 {
                    s.clear_search(); s.set_view(View::Artists);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 3 {
                    s.clear_search(); s.set_view(View::Albums);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 4 {
                    // 收藏已移除：第 4 项变成「最近播放」
                    s.clear_search(); s.set_view(View::Recent);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 5 {
                    s.clear_search(); s.set_view(View::Playlists);
                    redraw_main = true; redraw_side = true;
                }
                else if h.btn >= 40 && h.btn <= 46 {
                    // 歌单：40 新建 / 41 播放全部 / 42 添加歌曲 / 43 重命名
                    //       44 删除歌单 / 45 完成添加 / 46 返回总览
                    match h.btn {
                        40 => {
                            let pi = s.new_playlist();
                            s.set_view(View::Playlist(pi));
                            s.scroll_list = 0.0;
                            s.scroll_list_t = 0.0;
                        }
                        41 => {
                            let first = s.play_all();
                            drop(s);
                            if let Some(ti) = first {
                                play_at(&cb_state, &cb_audio, ti);
                            }
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        42 => {
                            if let View::Playlist(pi) = s.view {
                                s.set_view(View::PlaylistAdd(pi));
                                s.scroll_list = 0.0;
                                s.scroll_list_t = 0.0;
                            }
                        }
                        43 => {
                            if let View::Playlist(pi) = s.view {
                                let name = s.playlist_name(pi).to_string();
                                s.renaming = Some(pi);
                                unsafe {
                                    let saved = edit_text();
                                    *EDIT_SAVED.lock()
                                        .unwrap_or_else(|e| e.into_inner()) = Some(saved);
                                    let e = EDIT_HWND as HWND;
                                    if !e.is_null() {
                                        // 借用真的 EDIT：输入法 / 选区 / 粘贴全都现成
                                        let b = l.pl_title_box();
                                        SendMessageW(e, WM_SETFONT, font_for(18, 700), 1);
                                        SetWindowPos(e, HWND_TOP, b.left + 14, b.top + 5,
                                                     (b.right - b.left) - 28, 26, SWP_NOACTIVATE);
                                        edit_set_text(&name);
                                        edit_show(true);
                                        SetFocus(e);
                                        SendMessageW(e, 0x00B1, 0, -1); // EM_SETSEL：全选
                                        RENAME_DONE.store(0, Ordering::Relaxed);
                                        RENAME_ACTIVE.store(true, Ordering::Relaxed);
                                    }
                                }
                            }
                        }
                        44 => {
                            if let Some(pi) = s.hover_pl {
                                s.delete_playlist(pi);
                            }
                        }
                        45 => {
                            if let View::PlaylistAdd(pi) = s.view {
                                s.set_view(View::Playlist(pi));
                            }
                        }
                        46 => {
                            if matches!(s.view, View::Playlist(_) | View::PlaylistAdd(_)) {
                                s.set_view(View::Playlists);
                                s.scroll_list = 0.0;
                                s.scroll_list_t = 0.0;
                            } else if matches!(s.view, View::Artist(_)) {
                                s.set_view(View::Artists);
                                s.scroll_list = 0.0;
                                s.scroll_list_t = 0.0;
                            }
                        }
                        _ => {}
                    }
                    redraw_main = true;
                    redraw_side = true;
                }
                else if h.btn == 1 {
                    // 恢复态下第一次点播放：按恢复位置起播，而不是干翻转
                    let idle = !cb_audio.shared.playing.load(Ordering::Relaxed);
                    match (idle, s.current) {
                        (true, Some(ti)) if s.resume_ms > 0 => resume_play = Some((ti, s.resume_ms)),
                        _ => {
                            cb_audio.shared.playing.store(idle, Ordering::Relaxed);
                            redraw_bar = true;
                        }
                    }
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
                    // 右下角列表按钮：打开 / 关闭播放队列弹窗
                    s.queue_open = !s.queue_open;
                    if s.queue_open {
                        // 队列弹窗弹出的动画起点
                        s.anim_pop_at = crate::anim::now_ms();
                    }
                    s.queue_scroll = 0.0;
                    s.queue_scroll_t = 0.0;
                    redraw_main = true; redraw_bar = true;
                } else if h.btn == 64 || h.btn == 65 {
                    // 清空队列：弹窗与独立页同一个动作
                    s.queue_clear();
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if let Some(qi) = h.queue_remove {
                    // 行尾移除：正在播的那首不受影响，只是不再属于待播序列
                    s.queue_remove(qi);
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if h.btn == 34 || h.btn == 33 {
                    // 点弹窗外或点关闭：只收起弹窗
                    s.queue_open = false;
                    redraw_main = true; redraw_bar = true;
                } else if h.btn == 36 {
                    // 模式**单键**轮换三态：列表循环 → 单曲循环 → 随机 → 列表循环。
                    // 旧版把随机与循环拆成两颗独立开关，挤在一起看不清，已合并。
                    let next = s.play_mode.next();
                    s.set_play_mode(next);
                    s.cfg.play_mode = s.play_mode.as_str().to_string();
                    s.cfg.save();
                    s.queue_scroll = 0.0;
                    s.queue_scroll_t = 0.0;
                    redraw_main = true; redraw_bar = true; redraw_side = true;
                } else if h.btn == 48 {
                    // 音量键：开合竖向滑轨（Apple Music 式「点了才调」）
                    s.vol_open = !s.vol_open;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if h.btn == 39 {
                    // 底栏 •••：开合菜单
                    s.bar_menu = !s.bar_menu;
                    s.hover_bar_menu = None;
                    if s.bar_menu {
                        // 菜单弹出的动画起点；顺手把焦点收回主窗口，
                        // 否则 Esc 会被搜索框吃掉，菜单关不掉
                        s.anim_pop_at = crate::anim::now_ms();
                        unsafe { SetFocus(wh); }
                    }
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if h.btn == 43 {
                    // 点菜单外面：收起
                    s.bar_menu = false;
                    s.hover_bar_menu = None;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if (40..=41).contains(&h.btn) {
                    // 查看专辑 / 复制标题（收藏已移除）
                    let cur = s.current;
                    match h.btn {
                        40 => {
                            if let Some(ai) = cur.and_then(|i| s.tracks.get(i)).map(|t| t.album_idx) {
                                s.view = View::Album(ai);
                                s.selected = None;
                                s.scroll_list = 0.0;
                                s.scroll_list_t = 0.0;
                            }
                        }
                        _ => {
                            let title = cur.and_then(|i| s.tracks.get(i)).map(|t| t.title.clone());
                            if let Some(t) = title {
                                unsafe { crate::ui::ctx::copy_text(&t); }
                            }
                        }
                    }
                    s.bar_menu = false;
                    s.hover_bar_menu = None;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                } else if let Some(qi) = h.queue_row {
                    // 单击只选中高亮，双击才播放（和主列表一致）
                    if queue_row_is_double(qi) {
                        let list = s.queue_display();
                        if let Some(&ti) = list.get(qi) {
                            s.sync_shuffle_pos(ti);
                            drop(s);
                            play_at(&cb_state, &cb_audio, ti);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                    } else {
                        s.queue_selected = Some(qi);
                        redraw_main = true;
                    }
                } else {
                    if let Some(ci) = h.card {
                        // 卡片/行的槽位下标按当前内容源解释：专辑卡进专辑页，
                        // 歌曲卡直接播（宫格里 hover 就有播放键，点了就该响）
                        match s.grid_kind() {
                            GridKind::Albums => {
                                if let Some(&ai) = s.album_order.get(ci) {
                                    s.album_origin = s.view;
                                    s.set_view(View::Album(ai));
                                }
                            }
                            GridKind::Tracks => {
                                if let Some(ti) = s.order.get(ci).copied() {
                                    s.sync_shuffle_pos(ti);
                                    play_now = Some(ti);
                                }
                            }
                        }
                        redraw_main = true;
                    } else if let Some(hi) = h.heart {
                        // 歌单详情：行尾叉 = 移出；添加页：行尾 ＋/✓ = 加入 / 移出
                        if let View::Playlist(pi) = s.view {
                            if let Some(ti) = s.track_at_row(hi) {
                                s.remove_from_playlist(pi, ti);
                            }
                            redraw_main = true;
                        } else if let View::PlaylistAdd(pi) = s.view {
                            if let Some(ti) = s.track_at_row(hi) {
                                s.toggle_playlist(pi, ti);
                            }
                            redraw_main = true;
                        }
                    } else if let Some(ri) = h.row {
                        // 歌单总览：点行进详情
                        if s.view == View::Playlists {
                            s.set_view(View::Playlist(ri));
                            s.scroll_list = 0.0;
                            s.scroll_list_t = 0.0;
                            redraw_main = true;
                            redraw_side = true;
                        } else if let View::PlaylistAdd(pi) = s.view {
                            // 添加页：整行单击也能加 / 移出，不必非去点那个小图标
                            if let Some(ti) = s.track_at_row(ri) {
                                s.toggle_playlist(pi, ti);
                            }
                            redraw_main = true;
                        } else if s.view == View::Artists {
                            // 歌手总览：点行进这位歌手的详情页
                            s.set_view(View::Artist(ri));
                            s.scroll_list = 0.0;
                            s.scroll_list_t = 0.0;
                            redraw_main = true;
                            redraw_side = true;
                        } else {
                        let target = if s.view == View::Queue {
                            s.queue_display().get(ri).copied()
                        } else if s.search_query.is_empty() {
                            s.track_at_row(ri)
                        } else {
                            s.search_results().get(ri).copied()
                        };
                        if let Some(ti) = target {
                            // Ctrl / Shift = 多选：只改选区，不改当前播放、不触发双击播放
                            let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
                            let shift = unsafe { GetKeyState(VK_SHIFT) } < 0;
                            if ctrl || shift {
                                if ctrl { s.sel_toggle(ti); } else { s.sel_range_to(ti); }
                                s.last_click = None;
                                drop(s);
                                unsafe { InvalidateRect(ch, &l.main_panel(), 0); }
                                return;
                            }
                            s.sel_clear();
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
                        }
                    }
                }
                drop(s);
                if let Some((ti, ms)) = resume_play {
                    play_at(&cb_state, &cb_audio, ti);
                    cb_audio.shared.seek(ms);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if let Some(ti) = play_now {
                    play_at(&cb_state, &cb_audio, ti);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                }
                unsafe {
                    if redraw_main { InvalidateRect(ch, &l.main_panel(), 0); }
                    if redraw_bar { InvalidateRect(ch, &l.bar_panel(), 0); }
                    if redraw_side { InvalidateRect(ch, &l.side_panel(), 0); }
                }
            }
            nwg::Event::OnFileDrop if handle == window_handle || handle == canvas_handle => {
                let paths = data.on_file_drop().files();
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
                // 后台扫描：结果在下一帧由 `poll_scan` 应用。
                // 行为变化：不再"拖入即播第一首"，等曲库出现后由用户点播。
                begin_scan(&cb_state, &paths);
                unsafe { InvalidateRect(ch, ptr::null(), 0); }
            }
            nwg::Event::OnNotice => {
                // 托盘 / 媒体键：窗口过程只记动作，这里统一执行
                let Some(act) = tray::take_action() else { return };
                let toggle_play = || {
                    app::toggle_play(&cb_state, &cb_audio);
                    let (cw, chh) = client_size(ch);
                    let l = Layout::new(cw as f32, chh as f32);
                    unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                };
                let step = |forward: bool| {
                    let target = {
                        let mut s = cb_state.borrow_mut();
                        step_track(&mut s, forward)
                    };
                    if let Some(t) = target {
                        play_at(&cb_state, &cb_audio, t);
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                };
                match act {
                    tray::ACT_SHOW => unsafe {
                        tray::restore(wh);
                        InvalidateRect(ch, ptr::null(), 0);
                    },
                    tray::ACT_HIDE => {
                        // 窗口过程里已经完成隐藏（或降级为最小化），这里只负责省内存
                        if tray::is_hidden() {
                            unsafe {
                                cb_back.borrow_mut().release();
                                cb_imm.borrow_mut().release();
                            }
                            {
                                let mut s = cb_state.borrow_mut();
                                // 隐藏不等于退出：趁这里落盘一次，统计 / 播放模式 / 队列
                                // 不会因为直接杀进程而丢失
                                let ms = s.shown_elapsed_ms(cb_audio.shared.elapsed_ms());
                                s.persist_queue(ms);
                                s.cfg.save();
                                s.compact_covers();
                            }
                            crate::mem::trim_working_set();
                            return;
                        }
                        let tip = {
                            let s = cb_state.borrow();
                            s.current.and_then(|i| s.tracks.get(i))
                                .map(|t| format!("{} - {}", t.artist, t.title))
                                .unwrap_or_else(|| "关闭窗口不会退出播放".to_string())
                        };
                        // 只有真的藏起来了才进紧凑模式（托盘不可用时窗口还在）
                        if unsafe { tray::hide_to_tray(wh, &tip) } {
                            unsafe {
                                cb_back.borrow_mut().release();
                                cb_imm.borrow_mut().release();
                            }
                            cb_state.borrow_mut().compact_covers();
                            crate::mem::trim_working_set();
                        }
                    }
                    tray::ACT_HIDE_FAILED => {
                        // 托盘不可用：缩成迷你窗。窗口还在、还能控制播放，
                        // 比"窗口消失但进程还在"更容易理解。
                        {
                            let mut s = cb_state.borrow_mut();
                            unsafe { set_mini_mode(wh, ch, &mut s, true) };
                            s.notice = Some("系统托盘不可用，已切换为迷你窗（Ctrl+M 还原）".to_string());
                        }
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                    tray::ACT_MENU => {
                        let playing = cb_audio.shared.playing.load(Ordering::Relaxed);
                        let cmd = unsafe { tray::show_menu(wh, playing) };
                        match cmd {
                            tray::MENU_SHOW => unsafe {
                                tray::restore(wh);
                                InvalidateRect(ch, ptr::null(), 0);
                            },
                            tray::MENU_PLAY_PAUSE => toggle_play(),
                            tray::MENU_PREV => step(false),
                            tray::MENU_NEXT => step(true),
                            tray::MENU_MINI => {
                                let want = !cb_state.borrow().mini;
                                unsafe { set_mini_mode(wh, ch, &mut cb_state.borrow_mut(), want); }
                            }
                            tray::MENU_QUIT => {
                                tray::allow_quit();
                                unsafe { PostMessageW(wh, WM_CLOSE, 0, 0); }
                            }
                            _ => {}
                        }
                    }
                    tray::ACT_PLAY_PAUSE => toggle_play(),
                    tray::ACT_PREV => step(false),
                    tray::ACT_NEXT => step(true),
                    _ => {}
                }
            }
            nwg::Event::OnKeyPress if handle == canvas_handle || handle == window_handle => {
                // 确认框是模态：除 Esc 外的按键都不该漏到播放/搜索
                if cb_state.borrow().close_ask && data.on_key() != 0x1B { return; }
                match data.on_key() {
                    0x20 => {
                        // 空格：恢复态下第一次按会从上次位置起播
                        app::toggle_play(&cb_state, &cb_audio);
                        let (cw, chh) = client_size(ch);
                        let l = Layout::new(cw as f32, chh as f32);
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                    }
                    0x01 => {
                        // Ctrl+A：全选当前页可见曲目（搜索结果页选中搜索结果）
                        if unsafe { GetKeyState(VK_CONTROL) } < 0 {
                            let mut s = cb_state.borrow_mut();
                            if !s.uses_grid() {
                                for t in s.visible_track_seq() { s.sel.insert(t); }
                                s.sel_anchor = s.sel.iter().next().copied();
                                drop(s);
                                unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            }
                        }
                    }
                    0x1B => {
                        let mut s = cb_state.borrow_mut();
                        if s.bar_menu {
                            s.bar_menu = false;
                            s.hover_bar_menu = None;
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        if s.close_ask {
                            // Esc = 取消，什么都不发生
                            s.close_ask = false;
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        // 设置子页面：Esc 先退回设置根列表
                        if s.view == crate::state::View::Settings && s.settings_page != 0 {
                            s.settings_page = 0;
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        // 扫描中：Esc 先取消扫描（后台在下一个文件处停）
                        if s.scan_running() {
                            s.cancel_scan();
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        if !s.sel.is_empty() {
                            // Esc 先退多选，再谈关菜单 / 弹窗 / 退沉浸
                            s.sel_clear();
                            drop(s);
                            unsafe { InvalidateRect(ch, ptr::null(), 0); }
                            return;
                        }
                        if s.ctx.is_some() {
                            // 右键菜单最先关：Esc 只收起菜单，不动视图
                            s.ctx = None;
                            s.hover_ctx = None;
                        } else if s.queue_open {
                            // 和其余分支一样只改状态，末尾统一 drop + 重绘
                            s.queue_open = false;
                        } else if !s.search_query.is_empty() || !s.search_input.is_empty() {
                            // escape means "leave the results" before anything else
                            s.clear_search();
                            unsafe { edit_set_text(""); }
                        } else if s.immersive {
                            s.immersive = false;
                        } else if matches!(s.view, View::Album(_)) {
                            let back = s.album_origin;
                            s.set_view(back);
                        } else if matches!(s.view, View::Playlist(_) | View::PlaylistAdd(_)) {
                            // 歌单详情 / 添加页：Esc 退回歌单总览（和返回箭头一致）
                            s.set_view(View::Playlists);
                            s.scroll_list = 0.0;
                            s.scroll_list_t = 0.0;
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
                    0x26 | 0x28 => {
                        // ↑↓ 音量：步长 0.05，落盘并在底栏显示
                        let mut s = cb_state.borrow_mut();
                        let v = (s.cfg.volume
                            + if data.on_key() == 0x26 { 0.05 } else { -0.05 })
                            .clamp(0.0, 1.0);
                        s.cfg.volume = v;
                        s.cfg.save();
                        cb_audio.shared.set_volume(v);
                        drop(s);
                        let (cw, chh) = client_size(ch);
                        let l = Layout::new(cw as f32, chh as f32);
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                    }
                    0x0D if unsafe { GetKeyState(VK_CONTROL) } < 0 => {
                        // Ctrl+M：迷你模式开关（无 Ctrl 的回车仍走搜索提交）
                        let want = !cb_state.borrow().mini;
                        unsafe { set_mini_mode(wh, ch, &mut cb_state.borrow_mut(), want); }
                    }
                    0x06 => {
                        // Ctrl+F：on_key 返回的是控制字符 0x06，再确认 Ctrl 确实按下
                        if unsafe { GetKeyState(VK_CONTROL) } < 0 {
                            unsafe {
                                let e = EDIT_HWND as HWND;
                                if !e.is_null() { SetFocus(e); }
                            }
                        }
                    }
                    _ => {}
                }
            }
            nwg::Event::OnResize | nwg::Event::OnWindowMaximize if handle == window_handle => {
                // 最小化：进紧凑模式。UI 的全部位图都不可见，留着纯浪费；
                // 只保住音频缓冲、解码上下文和当前专辑封面，恢复时按需重建。
                if unsafe { IsIconic(wh) } != 0 {
                    unsafe {
                        cb_back.borrow_mut().release();
                        cb_imm.borrow_mut().release();
                    }
                    cb_state.borrow_mut().compact_covers();
                    crate::mem::trim_working_set();
                    return;
                }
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
                // 队列与播放位置：下次启动原样恢复（路径 + 队列下标 + 毫秒）
                let ms = s.shown_elapsed_ms(cb_audio.shared.elapsed_ms());
                s.persist_queue(ms);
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
    // 托盘图标必须在窗口销毁前移除，否则任务栏会留下一个死图标
    unsafe { tray::remove(wh); }
    crate::mem::print_peak();
    state.borrow_mut().dispose_all();
    unsafe {
        back.borrow_mut().release();
        imm.borrow_mut().release();
        GdiplusShutdown(token);
    }
}
