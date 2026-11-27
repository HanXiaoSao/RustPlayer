//! 自绘界面的命中协调器与四块面板的模块声明。
#![allow(unused_imports)]

pub(crate) mod content;
pub(crate) mod immersive;
pub(crate) mod player_bar;
pub(crate) mod sidebar;
pub(crate) mod top_bar;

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
use crate::layout::Layout;
use crate::state::State;


pub(crate) struct Hit {
    pub(crate) nav: u8,
    pub(crate) card: Option<usize>,
    pub(crate) row: Option<usize>,
    /// row index whose heart was clicked
    pub(crate) heart: Option<usize>,
    /// settings row whose remove button was clicked
    pub(crate) folder: Option<usize>,
    /// sidebar folder row that was clicked
    pub(crate) nav_folder: Option<usize>,
    /// A-Z rail slot under the cursor
    pub(crate) letter: Option<usize>,
    pub(crate) btn: u8,
    pub(crate) menu: Option<usize>,
}

/// 全窗口命中：按绘制时的**同一顺序**向各面板询问，谁先截住就返回。
///
/// 顺序不能改：底栏那一段是覆盖式写入（封面命中后还会被传输按钮再覆盖一次），
/// 搜索结果 / 设置页 / A-Z 则是互斥的提前返回。改成“按矩形互斥派发”会改变语义。
pub(crate) fn hit_test(s: &State, l: &Layout, x: f32, y: f32) -> Hit {
    let mut h = Hit { nav: 0, card: None, row: None, heart: None, folder: None,
                     nav_folder: None, letter: None, btn: 0, menu: None };
    if top_bar::hit(s, l, x, y, &mut h) { return h; }
    player_bar::hit_artwork(s, l, x, y, &mut h);
    sidebar::hit(s, l, x, y, &mut h);
    player_bar::hit_transport(s, l, x, y, &mut h);
    if content::hit_toolbar(s, l, x, y, &mut h) { return h; }
    if content::hit_mode(s, l, x, y, &mut h) { return h; }
    if content::hit_search(s, l, x, y, &mut h) { return h; }
    if content::hit_settings(s, l, x, y, &mut h) { return h; }
    if content::hit_az(s, l, x, y, &mut h) { return h; }
    content::hit_locate(s, l, x, y, &mut h);
    content::hit_rows(s, l, x, y, &mut h);
    h
}

