//! 搜索框：原生 `EDIT` 子窗口的全部绑定（创建、定位、文本、悬停、改名借用）。
//!
//! 自绘窗口要支持中文输入法 / 选区 / 剪贴板，只能挂一个真的 EDIT；canvas 只画底下的胶囊。
//! 这些函数与 `main.rs` 里的 EDIT_* 静态量同源，因此留在同一 crate 根下访问。
use std::ptr;

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;

use winapi::ctypes::c_void;
use winapi::shared::windef::{HBRUSH, HGDIOBJ, HWND, RECT};
use winapi::shared::minwindef::{LPARAM, LRESULT, UINT, WPARAM};
use winapi::um::wingdi::{
    CreateSolidBrush, DeleteObject, SelectObject, SetBkMode, SetTextColor,
};
use winapi::um::winuser::{
    CallWindowProcW, CreateWindowExW, DrawTextW, GetClientRect, GetDC, GetFocus,
    GetWindowTextW, InvalidateRect, ReleaseDC, SendMessageW,
    SetFocus, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TrackMouseEvent, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    ES_LEFT, ES_AUTOHSCROLL, ES_NOHIDESEL, GWLP_WNDPROC, HWND_TOP, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, TME_LEAVE, TRACKMOUSEEVENT, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSELEAVE, WM_PAINT, WM_SETFOCUS,
    WM_SETFONT, WS_CHILD, WS_VISIBLE,
};

use crate::app::wide;
use crate::layout::Layout;
use crate::render::gfx::font_for;
use crate::theme::{c_mute, rgb, search_bg};
use crate::{CANVAS_HWND, MAIN_HWND};
// ---------------------------------------------------------------------------
// 共享状态：搜索框 / 改名的全部静态量都住在这里，和它们的唯一使用方同文件。
// 原始 wndproc 拿不到 `State`，只能先把输入记成原子量 / `Mutex`，由绘制线程消费。
// ---------------------------------------------------------------------------

/// search debounce: the timer only flips this flag, the paint applies the query
pub(crate) static SEARCH_FIRE: AtomicBool = AtomicBool::new(false);

pub(crate) const SEARCH_TIMER: usize = 11;

/// The search field is a real Win32 EDIT child: it owns the caret, the selection,
/// the clipboard and the IME, which is the only way typing reliably works for a
/// window that paints itself. The canvas only draws the capsule underneath.
pub(crate) static mut EDIT_HWND: usize = 0;

static mut OLD_EDIT_PROC: usize = 0;

/// 歌单详情页筛选框：第二个原生 EDIT（与搜索框互不影响）
pub(crate) static mut PL_EDIT_HWND: usize = 0;
static mut PL_OLD_PROC: usize = 0;
static mut PL_EDIT_SHOWN: bool = false;
pub(crate) static PL_EDIT_PENDING: Mutex<Option<String>> = Mutex::new(None);
static mut EDIT_BRUSH: usize = 0;

static mut EDIT_BRUSH_COLOR: u32 = 0;

/// text pushed by EN_CHANGE; consumed by the paint, which owns the app state.
/// Wrapped in a Mutex for interior mutability: a `static mut` here would force
/// a `&mut` to a static, which is UB under the 2024 rules.
pub(crate) static EDIT_PENDING: Mutex<Option<String>> = Mutex::new(None);

/// 歌单改名：借用搜索框那个真的 EDIT 子窗口（它有 caret / 选区 / 输入法）。
/// 改名前把搜索词备份到这里，结束后原样还回去。
pub(crate) static RENAME_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static RENAME_TEXT: Mutex<Option<String>> = Mutex::new(None);
/// 0 = 没发生，1 = 提交，2 = 取消
pub(crate) static RENAME_DONE: AtomicU8 = AtomicU8::new(0);
pub(crate) static EDIT_SAVED: Mutex<Option<String>> = Mutex::new(None);

static mut EDIT_SHOWN: bool = true;

/// the pointer left the window / the app lost activation: hover has to be dropped
pub(crate) static HOVER_LEAVE: AtomicBool = AtomicBool::new(false);

/// true while the pointer sits on the search EDIT, whose moves the canvas never sees
pub(crate) static mut EDIT_HOVER: bool = false;

/// 指针在原生 EDIT 内部按下：canvas 收不到这一对消息，按下态要自己记
pub(crate) static mut EDIT_PRESSED: bool = false;

pub(crate) const EN_CHANGE_CODE: u32 = 0x0300;

/// 搜索框占位文案。**只能**由 EDIT 自己画：canvas 画的占位会被这个子窗口的
/// 实色画刷整块盖掉（子窗口永远在兄弟窗口之上，且不会透出兄弟的绘制）。
const PLACEHOLDER: &str = "搜索歌曲、歌手、专辑或歌单";
const PL_PLACEHOLDER: &str = "筛选当前歌单";

/// 在空且未聚焦的输入框里补画占位。由 EDIT 的 `WM_PAINT` 调用，
/// 此时原生控件已经画完自己的底与文字，叠加一层灰字即可。
unsafe fn paint_placeholder(hwnd: HWND, text: &str) {
    let mut rc: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rc) == 0 {
        return;
    }
    let mut buf = [0u16; 1];
    if GetWindowTextW(hwnd, buf.as_mut_ptr(), 1) > 0 || GetFocus() == hwnd {
        return;
    }
    let hdc = GetDC(hwnd);
    if hdc.is_null() {
        return;
    }
    let font = font_for(12, 400);
    let old = if font == 0 { std::ptr::null_mut() } else {
        SelectObject(hdc, font as *mut c_void)
    };
    SetBkMode(hdc, 1); // TRANSPARENT
    SetTextColor(hdc, c_mute());
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom };
    DrawTextW(hdc, wide.as_ptr(), wide.len() as i32, &mut r,
              DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    if !old.is_null() {
        SelectObject(hdc, old);
    }
    ReleaseDC(hwnd, hdc);
}


pub(crate) unsafe fn edit_brush() -> HBRUSH {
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
pub(crate) unsafe fn track_leave(hwnd: HWND) {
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
pub(crate) unsafe fn hover_left() {
    HOVER_LEAVE.store(true, Ordering::Relaxed);
    let cv = CANVAS_HWND as HWND;
    if !cv.is_null() {
        InvalidateRect(cv, ptr::null(), 0);
    }
}

/// The search capsule draws its own focus ring. Focus and hover live in the
/// native EDIT child, so the canvas has to be told to repaint when they change.
pub(crate) unsafe fn edit_chrome_dirty() {
    let cv = CANVAS_HWND as HWND;
    if !cv.is_null() {
        InvalidateRect(cv, ptr::null(), 0);
    }
}

pub(crate) unsafe fn edit_place(l: &Layout) {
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
    // 单行 EDIT 把文字画在客户区顶端：高度收到 18、上下各留 7 才是视觉居中；
    // 左缘 38 = 设计稿 `padding 0 14` + 15px 放大镜 + `gap 9`，右缘同样留 14。
    SetWindowPos(e, HWND_TOP, b.left + 38, b.top + 7,
                 (b.right - b.left) - 52, 18,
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
pub(crate) fn edit_pending_store(t: String) {
    let mut g = EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *g = Some(t);
}

pub(crate) fn edit_pending_take() -> Option<String> {
    let mut g = EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    g.take()
}

pub(crate) unsafe fn edit_text() -> String {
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

pub(crate) unsafe fn edit_show(on: bool) {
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
    // EDIT 自己画完后再叠占位；留给 DefWindowProc 的画会被自己覆盖。
    if msg == WM_PAINT {
        if OLD_EDIT_PROC == 0 { return 0; }
        let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(OLD_EDIT_PROC);
        let ret = CallWindowProcW(Some(old), hwnd, msg, w, l);
        paint_placeholder(hwnd, PLACEHOLDER);
        return ret;
    }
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
    if msg == WM_LBUTTONUP
        && EDIT_PRESSED {
            EDIT_PRESSED = false;
            edit_chrome_dirty();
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

pub(crate) unsafe fn create_search_edit(parent: HWND) {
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
    OLD_EDIT_PROC = SetWindowLongPtrW(e, GWLP_WNDPROC, edit_proc as *const () as isize) as usize;
    // the canvas is a sibling that covers everything; without this the field is
    // focusable and typeable but painted over
    SetWindowPos(e, HWND_TOP, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

// ---------------------------------------------------------------------------
// 歌单筛选框（第二个原生 EDIT）
// ---------------------------------------------------------------------------
unsafe extern "system" fn pl_edit_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_PAINT {
        if PL_OLD_PROC == 0 { return 0; }
        let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(PL_OLD_PROC);
        let ret = CallWindowProcW(Some(old), hwnd, msg, w, l);
        paint_placeholder(hwnd, PL_PLACEHOLDER);
        return ret;
    }
    if msg == WM_KEYDOWN {
        match w as i32 {
            0x1B => {
                edit_set_text_hwnd(hwnd, "");
                edit_chrome_dirty();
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
    if msg == WM_SETFOCUS || msg == WM_KILLFOCUS {
        edit_chrome_dirty();
    }
    if PL_OLD_PROC == 0 {
        return 0;
    }
    let old: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(PL_OLD_PROC);
    CallWindowProcW(Some(old), hwnd, msg, w, l)
}

unsafe fn edit_set_text_hwnd(hwnd: HWND, t: &str) {
    let w = wide(t);
    SetWindowTextW(hwnd, w.as_ptr());
}

pub(crate) unsafe fn create_playlist_edit(parent: HWND) {
    if PL_EDIT_HWND != 0 {
        return;
    }
    let class = wide("EDIT");
    let style = WS_CHILD | ES_LEFT | ES_AUTOHSCROLL | ES_NOHIDESEL;
    let e = CreateWindowExW(0, class.as_ptr(), ptr::null(), style,
                            0, 0, 120, 18, parent, ptr::null_mut(), ptr::null_mut(),
                            ptr::null_mut());
    if e.is_null() {
        return;
    }
    PL_EDIT_HWND = e as usize;
    SendMessageW(e, WM_SETFONT, font_for(12, 400), 1);
    PL_OLD_PROC = SetWindowLongPtrW(e, GWLP_WNDPROC, pl_edit_proc as *const () as isize) as usize;
}

pub(crate) unsafe fn pl_edit_text() -> String {
    let e = PL_EDIT_HWND as HWND;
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

pub(crate) unsafe fn pl_edit_set_text(t: &str) {
    let e = PL_EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    edit_set_text_hwnd(e, t);
}

pub(crate) unsafe fn pl_edit_place(l: &Layout) {
    let e = PL_EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    let b = l.pl_filter_box();
    SetWindowPos(e, HWND_TOP, b.left + 10, b.top + 7,
                 (b.right - b.left) - 20, 16, SWP_NOACTIVATE);
}

pub(crate) unsafe fn pl_edit_show(on: bool) {
    let e = PL_EDIT_HWND as HWND;
    if e.is_null() || PL_EDIT_SHOWN == on {
        return;
    }
    PL_EDIT_SHOWN = on;
    ShowWindow(e, if on { 5 } else { 0 });
}

pub(crate) fn pl_edit_pending_store(t: String) {
    let mut g = PL_EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *g = Some(t);
}

pub(crate) fn pl_edit_pending_take() -> Option<String> {
    let mut g = PL_EDIT_PENDING.lock().unwrap_or_else(|e| e.into_inner());
    g.take()
}
