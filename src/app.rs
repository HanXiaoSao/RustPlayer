//! 控制层：扫描/重扫/选目录、播放与上一首下一首、队列辅助。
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
use crate::config;
use crate::audio::Audio;
use crate::flac::scan_flac;
use crate::layout::Layout;
use crate::lyrics::load_lrc;
use crate::state::{Mode, State, View, rebuild_albums};


/// Depth-first walk over a music folder. DirEntry::file_type does not follow
/// reparse points, so a junction pointing back up the tree cannot loop us; the
/// depth cap is the second belt for very deep libraries.
pub(crate) fn collect_flac(dir: &Path, out: &mut Vec<String>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            collect_flac(&p, out, depth + 1);
            continue;
        }
        let is_flac = p
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.eq_ignore_ascii_case("flac"))
            .unwrap_or(false);
        if is_flac {
            out.push(p.to_string_lossy().to_string());
        }
    }
}


pub(crate) fn add_paths(state: &Rc<RefCell<State>>, paths: &[String]) -> usize {
    let mut added = 0;
    let mut s = state.borrow_mut();
    // rescanning a folder must not duplicate the rows that are already there
    let mut known: HashSet<String> = s.tracks.iter().map(|t| t.path.clone()).collect();
    for p in paths {
        let path = Path::new(p);
        let mut files: Vec<String> = Vec::new();
        if path.is_dir() {
            // recursive: sub-folders are where most libraries actually live
            collect_flac(path, &mut files, 0);
            files.sort();
        } else if p.to_ascii_lowercase().ends_with(".flac") {
            files.push(p.clone());
        }
        for f in files {
            if known.contains(&f) { continue; }
            if let Some(t) = scan_flac(&f) {
                known.insert(f);
                s.tracks.push(t);
                added += 1;
            }
        }
    }
    if added > 0 {
        rebuild_albums(&mut s);
        s.refresh_order();
    }
    added
}


// ---------------------------------------------------------------------------
// Folder picker
//
// winapi 0.3 ships no SHBrowseForFolderW binding, so the two shell entry points
// are resolved at runtime. No new crate, no COM apartment to initialise: the
// plain dialog (BIF_EDITBOX, not BIF_NEWDIALOGSTYLE) needs neither.
// ---------------------------------------------------------------------------
#[repr(C)]
pub(crate) struct BrowseInfoW {
    pub(crate) hwnd_owner: HWND,
    pub(crate) pidl_root: *mut c_void,
    pub(crate) psz_display_name: *mut u16,
    pub(crate) lpsz_title: *const u16,
    pub(crate) ul_flags: u32,
    pub(crate) lpfn: *mut c_void,
    pub(crate) l_param: isize,
    pub(crate) i_image: i32,
}


pub(crate) const BIF_RETURNONLYFSDIRS: u32 = 0x0000_0001;

pub(crate) const BIF_EDITBOX: u32 = 0x0000_0010;


pub(crate) fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}


pub(crate) unsafe fn pick_folder(owner: HWND) -> Option<String> {
    let shell = LoadLibraryW(wide("shell32.dll").as_ptr());
    if shell.is_null() {
        return None;
    }
    let p_browse = GetProcAddress(shell, b"SHBrowseForFolderW\0".as_ptr() as *const i8);
    let p_path = GetProcAddress(shell, b"SHGetPathFromIDListW\0".as_ptr() as *const i8);
    if p_browse.is_null() || p_path.is_null() {
        return None;
    }
    let browse: unsafe extern "system" fn(*mut BrowseInfoW) -> *mut c_void =
        std::mem::transmute(p_browse);
    let get_path: unsafe extern "system" fn(*mut c_void, *mut u16) -> i32 =
        std::mem::transmute(p_path);

    let title = wide("选择一个音乐文件夹");
    let mut display = [0u16; 260];
    let mut bi = BrowseInfoW {
        hwnd_owner: owner,
        pidl_root: ptr::null_mut(),
        psz_display_name: display.as_mut_ptr(),
        lpsz_title: title.as_ptr(),
        ul_flags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX,
        lpfn: ptr::null_mut(),
        l_param: 0,
        i_image: 0,
    };
    let pidl = browse(&mut bi);
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let ok = get_path(pidl, buf.as_mut_ptr());

    // the PIDL belongs to the shell task allocator
    let ole = LoadLibraryW(wide("ole32.dll").as_ptr());
    if !ole.is_null() {
        let p_free = GetProcAddress(ole, b"CoTaskMemFree\0".as_ptr() as *const i8);
        if !p_free.is_null() {
            let free: unsafe extern "system" fn(*mut c_void) = std::mem::transmute(p_free);
            free(pidl);
        }
    }

    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len]))
}


/// Pick a folder, remember it, scan it, and show the result. `owner` is only
/// the dialog parent; repaints must go to the canvas, which covers the client.
pub(crate) fn add_folder(state: &Rc<RefCell<State>>, owner: HWND, canvas: HWND) {
    let Some(dir) = (unsafe { pick_folder(owner) }) else { return };
    {
        let mut s = state.borrow_mut();
        if !s.cfg.folders.iter().any(|x| x.eq_ignore_ascii_case(&dir)) {
            s.cfg.folders.push(dir.clone());
            s.cfg.save();
        }
        if s.view == View::Settings {
            s.set_view(View::Library);
        }
    }
    add_paths(state, &[dir]);
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}


pub(crate) fn rescan_library(state: &Rc<RefCell<State>>, canvas: HWND) {
    let folders = state.borrow().cfg.folders.clone();
    if folders.is_empty() {
        return;
    }
    add_paths(state, &folders);
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}


/// Drop the whole index and rebuild it from the configured folders. Album
/// indices are the key of the cover cache, so everything has to go together.
pub(crate) fn reload_library(state: &Rc<RefCell<State>>, audio: &Audio, canvas: HWND) {
    audio.shared.playing.store(false, Ordering::Relaxed);
    {
        let mut s = state.borrow_mut();
        s.dispose_all();
        s.tracks.clear();
        s.albums.clear();
        s.current = None;
        s.recent.clear();
        s.order.clear();
        s.album_order.clear();
        s.shuffle.clear();
        s.shuffle_pos = 0;
        s.failed.clear();
        s.lrc.clear();
        s.lrc_idx = -1;
        s.scroll_grid = 0.0;
        s.scroll_list = 0.0;
        s.hover_folder = None;
        s.hover_row = None;
        s.hover_card = None;
        s.cover_gen += 1; // in-flight decodes belong to the old index space
        // an album page would point at an album that no longer exists
        if matches!(s.view, View::Album(_)) {
            s.view = View::Library;
        }
    }
    let folders = state.borrow().cfg.folders.clone();
    if !folders.is_empty() {
        add_paths(state, &folders);
    }
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}


pub(crate) fn play_at(state: &Rc<RefCell<State>>, audio: &Audio, idx: usize) {
    let mut s = state.borrow_mut();
    if idx >= s.tracks.len() { return; }
    s.current = Some(idx);
    s.sync_shuffle_pos(idx);
    // most-recent-first, capped so the list stays small
    s.recent.retain(|&x| x != idx);
    s.recent.insert(0, idx);
    s.recent.truncate(40);
    let path = s.tracks[idx].path.clone();
    s.lrc = load_lrc(&path);
    s.lrc_idx = -1;
    if s.view == View::Recent { s.refresh_order(); }
    // keep the playing row inside the list viewport
    if let Some(pos) = s.order.iter().position(|&x| x == idx) {
        let l = Layout::new(1280.0, 800.0);
        let vis = (l.main_h - l.head_h) / l.row_h;
        let top = s.scroll_list / l.row_h;
        if pos as f32 >= top + vis || (pos as f32) < top {
            s.scroll_list = (pos as f32 - vis * 0.5).max(0.0) * l.row_h;
        }
    }
    drop(s);
    audio.shared.gen.fetch_add(1, Ordering::Relaxed);
    audio.shared.track_start.store(audio.shared.frames_out.load(Ordering::Relaxed), Ordering::Relaxed);
    audio.shared.cv.notify_all();
    audio.shared.playing.store(true, Ordering::Relaxed);
    let _ = audio.tx.send(path);
}


pub(crate) fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}


/// next / previous track: the shuffled queue when shuffle is on, otherwise the
/// visible rows in order - never the whole library behind a folder filter.
pub(crate) fn step_track(s: &mut State, forward: bool) -> Option<usize> {
    if let Some(i) = s.shuffle_step(forward) {
        return Some(i);
    }
    let list = s.visible_tracks();
    let n = list.len();
    if n == 0 {
        return None;
    }
    let pos = s.current.and_then(|c| list.iter().position(|&x| x == c));
    let next = match pos {
        Some(p) => {
            if forward {
                (p + 1) % n
            } else {
                (p + n - 1) % n
            }
        }
        None => 0,
    };
    Some(list[next])
}


pub(crate) unsafe fn window_box(h: HWND) -> Option<config::WindowBox> {
    let mut r: RECT = std::mem::zeroed();
    if GetWindowRect(h, &mut r) == 0 {
        return None;
    }
    Some(config::WindowBox { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}


pub(crate) fn want_set(s: &State, l: &Layout) -> Vec<usize> {
    let mut w: Vec<usize> = Vec::with_capacity(24);
    if let Some(ai) = s.album_of_current() { w.push(ai); }
    if let View::Album(ai) = s.view { w.push(ai); }
    if s.view == View::Library && s.mode == Mode::Grid {
        let top = l.grid_y() - 160.0;
        let bot = l.grid_y() + l.grid_view_h() + 160.0;
        for (slot, &ai) in s.album_order.iter().enumerate() {
            let (_, y) = l.card_pos(slot, s.scroll_grid);
            if y + l.card_h > top && y < bot { w.push(ai); }
        }
    }
    w
}
