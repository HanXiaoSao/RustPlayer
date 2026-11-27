//! 左侧面板：导航、文件夹列表与折叠、设置入口、曲库统计。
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
use crate::render::gfx::{GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, ellipsize, fill_round, glyph_clock, glyph_disc, glyph_gear, glyph_list, rounded_path, text};
use crate::layout::{Layout, rect_hit};
use crate::state::{State, View};
use crate::theme::{c_dim, c_faint, c_mute, c_text, g_accent, g_mute, g_side, g_text, ga, hov, is_dark, th};
use crate::ui::Hit;


pub(crate) unsafe fn draw_sidebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    fill_round(g, l.side_x, l.side_y, l.side_w, l.side_h, 16.0, g_side());
    // 1 px hairline: white-on-beige needs an edge to read as a panel
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(hov(if is_dark() { 10 } else { 22 }), 1.0, 2, &mut pen) == 0
        && !pen.is_null() {
        let p = rounded_path(l.side_x + 0.5, l.side_y + 0.5, l.side_w - 1.0, l.side_h - 1.0, 15.5);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }

    text(hdc, "音乐库", (l.side_x + 20.0) as i32, (l.side_y + 16.0) as i32,
         c_faint(), 10, 600);

    let items = ["本地音乐", "最近播放", "全部歌曲"];
    for (i, label) in items.iter().enumerate() {
        let r = l.nav_rect(i);
        let active = match (i, s.view) {
            (0, View::Library) => true,
            (1, View::Recent) => true,
            (2, View::AllSongs) => true,
            (_, View::Album(_)) if i == 0 => true,
            _ => false,
        };
        let hover = s.hover_nav == i as u8 + 1;
        let press = s.pressed_nav == i as u8 + 1;
        if active {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 10.0, hov(24));
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 10.0, hov(if press { 22 } else { 10 }));
        }
        let icon_c = (r.left as f32 + 18.0, (r.top + r.bottom) as f32 * 0.5);
        let icol = if active { g_accent() } else { g_mute() };
        match i {
            0 => glyph_disc(g, icon_c.0, icon_c.1, 7.0, icol),
            1 => glyph_clock(g, icon_c.0, icon_c.1, 7.0, icol),
            _ => glyph_list(g, icon_c.0, icon_c.1, 8.0, icol),
        }
        text(hdc, label, r.left + 34, (r.top as f32 + 9.0) as i32,
             if active { c_text() } else { c_dim() }, 12,
             if active { 600 } else { 400 });
    }

    fill_round(g, l.side_x + 16.0, l.side_y + 168.0, l.side_w - 32.0, 1.0, 0.5, hov(10));

    // folders: the caption row itself folds the list
    let hdr = l.folders_header();
    let hhot = s.hover_btn == 28 || s.pressed_btn == 28;
    if hhot {
        fill_round(g, hdr.left as f32, hdr.top as f32, (hdr.right - hdr.left) as f32,
                   (hdr.bottom - hdr.top) as f32, 7.0,
                   hov(if s.pressed_btn == 28 { 24 } else { 10 }));
    }
    text(hdc, "文件夹", (l.side_x + 20.0) as i32, (hdr.top as f32 + 8.0) as i32,
         if hhot { c_dim() } else { c_faint() }, 10, 600);

    // collapse arrow, right end of the header
    let tg = l.folders_toggle();
    let (tcx, tcy) = ((tg.left + tg.right) as f32 * 0.5, (tg.top + tg.bottom) as f32 * 0.5);
    let tcol = if s.hover_btn == 28 { g_text() } else { ga(255, th().faint) };
    {
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(tcol, 1.6, 2, &mut pen) == 0 && !pen.is_null() {
            if s.cfg.folders_open {
                GdipDrawLine(g, pen, tcx - 4.0, tcy - 2.0, tcx, tcy + 2.0);
                GdipDrawLine(g, pen, tcx, tcy + 2.0, tcx + 4.0, tcy - 2.0);
            } else {
                GdipDrawLine(g, pen, tcx - 2.0, tcy - 4.0, tcx + 2.0, tcy);
                GdipDrawLine(g, pen, tcx + 2.0, tcy, tcx - 2.0, tcy + 4.0);
            }
            GdipDeletePen(pen);
        }
    }

    let groups = s.folder_groups();
    if s.cfg.folders_open && groups.is_empty() {
        text(hdc, "未添加", (l.side_x + 20.0) as i32, (l.side_y + 214.0) as i32,
             c_faint(), 11, 400);
    }
    let shown = if s.cfg.folders_open { 7 } else { 0 };
    for (i, (dir, name, _)) in groups.iter().take(shown).enumerate() {
        let r = l.folder_nav_rect(i);
        let active = s.folder_filter.as_deref() == Some(dir.as_str());
        let hover = s.hover_nav_folder == Some(i);
        let press = s.pressed_folder == Some(i);
        if active {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 10.0, hov(24));
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 10.0, hov(if press { 22 } else { 10 }));
        }
        let fy = (r.top + r.bottom) as f32 * 0.5;
        let fx = r.left as f32 + 14.0;
        let icol = if active { g_accent() } else { g_mute() };
        fill_round(g, fx - 6.0, fy - 6.5, 5.0, 4.0, 1.5, icol);
        fill_round(g, fx - 6.0, fy - 4.5, 13.0, 10.0, 2.0, icol);
        let nm = ellipsize(hdc, name, 11, 400, (l.side_w - 74.0) as i32);
        text(hdc, &nm, r.left + 26, (r.top as f32 + 9.0) as i32,
             if active { c_text() } else { c_dim() }, 11,
             if active { 600 } else { 400 });
    }

    // settings lives at the very bottom, above the library stats
    let sr = l.settings_rect();
    let sactive = s.view == View::Settings;
    let shot = s.hover_nav == 4;
    let spress = s.pressed_nav == 4;
    if sactive {
        fill_round(g, sr.left as f32, sr.top as f32, (sr.right - sr.left) as f32,
                   (sr.bottom - sr.top) as f32, 10.0, hov(24));
    } else if shot || spress {
        fill_round(g, sr.left as f32, sr.top as f32, (sr.right - sr.left) as f32,
                   (sr.bottom - sr.top) as f32, 10.0, hov(if spress { 22 } else { 10 }));
    }
    let gcx = sr.left as f32 + 18.0;
    let gcy = (sr.top + sr.bottom) as f32 * 0.5;
    glyph_gear(g, gcx, gcy, 7.5, if sactive { g_accent() } else { g_mute() });
    text(hdc, "设置", sr.left + 34, (sr.top as f32 + 9.0) as i32,
         if sactive { c_text() } else { c_dim() }, 12,
         if sactive { 600 } else { 400 });

    // library stats at the bottom of the panel
    let n = s.tracks.len();
    let total: u32 = s.tracks.iter().map(|t| t.duration).sum();
    let stat = format!("{} 首  ·  {} 张专辑", n, s.albums.len());
    text(hdc, &stat, (l.side_x + 20.0) as i32,
         (l.side_y + l.side_h - 46.0) as i32, c_mute(), 10, 400);
    let stat2 = format!("{}:{:02}:{:02}", total / 3600, (total / 60) % 60, total % 60);
    text(hdc, &stat2, (l.side_x + 20.0) as i32,
         (l.side_y + l.side_h - 30.0) as i32, c_faint(), 10, 400);
}

/// 侧栏：三个导航项、设置、文件夹折叠头、文件夹行。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    for i in 0..3 {
        if rect_hit(&l.nav_rect(i), x, y) { h.nav = i as u8 + 1; }
    }
    if rect_hit(&l.settings_rect(), x, y) { h.nav = 4; }
    if rect_hit(&l.folders_header(), x, y) { h.btn = 28; }
    if s.cfg.folders_open {
        for i in 0..s.folder_groups().len().min(7) {
            if rect_hit(&l.folder_nav_rect(i), x, y) { h.nav_folder = Some(i); }
        }
    }
}

