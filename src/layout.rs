//! 纯几何：标题栏 / 侧栏 / 内容 / 底栏的矩形与方法。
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
use crate::state::View;


// ---------------------------------------------------------------------------
// Layout - sidebar / content / floating bar, under a self-drawn title strip
// ---------------------------------------------------------------------------
pub(crate) const TITLE_H: f32 = 44.0;

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) side_x: f32,
    pub(crate) side_y: f32,
    pub(crate) side_w: f32,
    pub(crate) side_h: f32,
    pub(crate) main_x: f32,
    pub(crate) main_y: f32,
    pub(crate) main_w: f32,
    pub(crate) main_h: f32,
    pub(crate) bar_x: f32,
    pub(crate) bar_y: f32,
    pub(crate) bar_w: f32,
    pub(crate) bar_h: f32,
    pub(crate) card_w: f32,
    pub(crate) card_h: f32,
    pub(crate) gap_x: f32,
    pub(crate) gap_y: f32,
    pub(crate) cols: usize,
    pub(crate) row_h: f32,
    pub(crate) head_h: f32,
}


impl Layout {
    pub(crate) fn new(w: f32, h: f32) -> Layout {
        let pad = 10.0f32;
        let bar_h = 84.0f32;
        let bar_y = (h - pad - bar_h).max(240.0);
        let side_w = 200.0f32;
        let side_x = pad;
        let side_y = TITLE_H;
        let side_h = (bar_y - 8.0 - pad).max(120.0);
        let main_x = side_x + side_w + 12.0;
        let main_w = (w - main_x - pad).max(200.0);
        let card_w = 160.0f32;
        let gap_x = 20.0f32;
        let cols = ((((main_w - 24.0) + gap_x) / (card_w + gap_x)).floor() as i32).max(1) as usize;
        Layout {
            w,
            h,
            side_x,
            side_y,
            side_w,
            side_h,
            main_x,
            main_y: TITLE_H,
            main_w,
            main_h: side_h,
            bar_x: pad,
            bar_y,
            bar_w: (w - pad * 2.0).max(400.0),
            bar_h,
            card_w,
            card_h: card_w + 46.0,
            gap_x,
            gap_y: 26.0,
            cols,
            row_h: 54.0,
            head_h: 86.0,
        }
    }

    /// window buttons live in the title strip, right aligned
    pub(crate) fn wbtn(&self, i: usize) -> RECT {
        let w = 40.0;
        let x = self.w - 8.0 - (3.0 - i as f32) * w;
        // 44 px strip, 30 px button: 7 px of padding puts the centre on 22
        rect(x, 7.0, w, 30.0)
    }
    pub(crate) fn theme_btn(&self) -> RECT {
        rect(self.w - 8.0 - 3.0 * 40.0 - 40.0, 7.0, 34.0, 30.0)
    }
    pub(crate) fn immersive_btn(&self) -> RECT {
        let b = self.theme_btn();
        rect(b.left as f32 - 38.0, b.top as f32, 34.0, 30.0)
    }

    /// x of the first card column (the grid is centred in the content area)
    pub(crate) fn grid_x(&self) -> f32 {
        let total = self.cols as f32 * self.card_w + (self.cols as f32 - 1.0) * self.gap_x;
        self.main_x + ((self.main_w - total) * 0.5).max(4.0)
    }
    /// first baseline of the table header; the album page has a shorter header
    pub(crate) fn table_top(&self, view: View) -> f32 {
        match view {
            View::Album(_) => self.main_y + 104.0,
            _ => self.main_y + self.head_h - 8.0,
        }
    }
    /// first row of the table, below the column labels
    pub(crate) fn list_top(&self, view: View) -> f32 {
        self.table_top(view) + 38.0
    }
    pub(crate) fn list_view_h(&self, view: View) -> f32 {
        (self.main_h - (self.list_top(view) - self.main_y) - 4.0).max(60.0)
    }
    pub(crate) fn grid_y(&self) -> f32 {
        self.main_y + self.head_h
    }
    pub(crate) fn grid_view_h(&self) -> f32 {
        (self.main_h - self.head_h - 6.0).max(60.0)
    }
    pub(crate) fn card_pos(&self, idx: usize, scroll: f32) -> (f32, f32) {
        let row = idx / self.cols;
        let col = idx % self.cols;
        (
            self.grid_x() + col as f32 * (self.card_w + self.gap_x),
            self.grid_y() + row as f32 * (self.card_h + self.gap_y) - scroll,
        )
    }

    pub(crate) fn nav_rect(&self, i: usize) -> RECT {
        let y = self.side_y + 34.0 + i as f32 * 42.0;
        rect(self.side_x + 10.0, y, self.side_w - 20.0, 36.0)
    }

    pub(crate) fn play_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5, self.bar_y + 26.0)
    }
    pub(crate) fn prev_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5 - 48.0, self.bar_y + 26.0)
    }
    pub(crate) fn next_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5 + 48.0, self.bar_y + 26.0)
    }
    pub(crate) fn progress(&self) -> (f32, f32, f32, f32) {
        let cx = self.bar_x + self.bar_w * 0.5;
        (cx - 180.0, self.bar_y + 60.0, 360.0, 4.0)
    }
    pub(crate) fn volume(&self) -> (f32, f32, f32, f32) {
        let right = self.bar_x + self.bar_w - 46.0;
        (right - 84.0, self.bar_y + 40.0, 84.0, 3.0)
    }
    pub(crate) fn list_btn_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w - 26.0, self.bar_y + 42.0)
    }

    pub(crate) fn toggle_btn(&self) -> RECT {
        let b = self.sort_btn();
        rect(b.left as f32 - 38.0, b.top as f32, 30.0, 30.0)
    }
    pub(crate) fn sort_btn(&self) -> RECT {
        rect(self.main_x + self.main_w - 120.0, self.main_y + 10.0, 112.0, 30.0)
    }
    /// sidebar folder rows, under the 文件夹 label
    pub(crate) fn folder_nav_rect(&self, i: usize) -> RECT {
        rect(self.side_x + 10.0, self.side_y + 208.0 + i as f32 * 34.0,
             self.side_w - 20.0, 30.0)
    }

    /// sidebar entry, pinned above the library stats
    pub(crate) fn settings_rect(&self) -> RECT {
        rect(self.side_x + 10.0, self.side_y + self.side_h - 106.0, self.side_w - 20.0, 36.0)
    }
    pub(crate) fn settings_add_btn(&self) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 96.0, 168.0, 36.0)
    }
    pub(crate) fn settings_rescan_btn(&self) -> RECT {
        rect(self.main_x + 182.0, self.main_y + 96.0, 96.0, 36.0)
    }
    pub(crate) fn settings_row(&self, i: usize) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 176.0 + i as f32 * 52.0,
             (self.main_w - 8.0).min(620.0), 42.0)
    }
    pub(crate) fn settings_remove(&self, i: usize) -> RECT {
        let r = self.settings_row(i);
        rect(r.right as f32 - 34.0, r.top as f32 + 9.0, 24.0, 24.0)
    }
    /// the "add a folder" call to action inside the empty library state
    pub(crate) fn empty_add_btn(&self) -> RECT {
        let mid = self.main_y + self.head_h + (self.main_h - self.head_h) * 0.5;
        rect(self.main_x + self.main_w * 0.5 - 84.0, mid + 42.0, 168.0, 40.0)
    }

    /// A-Z rail: a narrow column hugging the right edge of the content
    pub(crate) fn az_area(&self, view: View, grid: bool) -> RECT {
        if grid {
            rect(self.main_x + self.main_w - 25.0, self.grid_y(), 18.0, self.grid_view_h())
        } else {
            rect(self.main_x + self.main_w - 25.0, self.list_top(view), 18.0,
                 self.list_view_h(view))
        }
    }
    pub(crate) fn az_slot(&self, area: RECT, i: usize, n: usize) -> RECT {
        let h = (area.bottom - area.top) as f32 / n as f32;
        rect(area.left as f32, area.top as f32 + i as f32 * h,
             (area.right - area.left) as f32, h)
    }

    /// search field, centred in the self-drawn title strip. Clamped so a narrow
    /// window cannot push it under the theme / immersive buttons.
    pub(crate) fn search_box(&self) -> RECT {
        let w = 300.0f32;
        let min_left = 168.0f32;
        let max_left = (self.w - 216.0 - w).max(min_left);
        let left = ((self.w - w) * 0.5).clamp(min_left, max_left);
        rect(left, 9.0, w, 26.0)
    }

    /// transport mode: a round icon pill and a separate label pill, both clickable
    pub(crate) fn play_mode_icon(&self) -> RECT {
        rect(self.main_x + 176.0, self.main_y + 35.0, 36.0, 27.0)
    }
    pub(crate) fn play_mode_label(&self) -> RECT {
        rect(self.main_x + 218.0, self.main_y + 35.0, 104.0, 27.0)
    }
    /// the whole 文件夹 caption row toggles the list, not just the arrow
    pub(crate) fn folders_header(&self) -> RECT {
        rect(self.side_x + 8.0, self.side_y + 178.0, self.side_w - 16.0, 26.0)
    }
    /// arrow inside the header, right aligned - drawing only
    pub(crate) fn folders_toggle(&self) -> RECT {
        let h = self.folders_header();
        rect(h.right as f32 - 22.0, h.top as f32 + 4.0, 14.0, 18.0)
    }
    /// floating "jump to the playing track" button
    pub(crate) fn locate_btn(&self) -> RECT {
        rect(self.main_x + self.main_w - 84.0, self.main_y + self.main_h - 104.0, 34.0, 34.0)
    }
    pub(crate) fn menu_rect(&self) -> RECT {
        let b = self.sort_btn();
        rect(b.left as f32 + 2.0, b.bottom as f32 + 6.0, 112.0, 4.0 * 34.0 + 10.0)
    }
    pub(crate) fn menu_item(&self, i: usize) -> RECT {
        let m = self.menu_rect();
        rect(m.left as f32 + 5.0, m.top as f32 + 5.0 + i as f32 * 34.0,
             (m.right - m.left) as f32 - 10.0, 34.0)
    }
    /// x of the title / artist / album columns and the right edge for duration
    pub(crate) fn cols(&self) -> (f32, f32, f32, f32) {
        let x0 = self.main_x + 4.0;
        let w = self.main_w - 8.0;
        let idx_w = 38.0;
        let dur_w = 64.0;
        let album_w = (w * 0.24).clamp(120.0, 250.0);
        let artist_w = (w * 0.20).clamp(110.0, 210.0);
        let title_x = x0 + idx_w;
        let artist_x = x0 + w - dur_w - album_w - artist_w;
        let album_x = artist_x + artist_w;
        // 26 px of the right edge belong to the A-Z rail
        (title_x, artist_x, album_x, x0 + w - 34.0)
    }

    pub(crate) fn title_panel(&self) -> RECT {
        rect(0.0, 0.0, self.w, TITLE_H)
    }
    pub(crate) fn side_panel(&self) -> RECT {
        rect(self.side_x - 6.0, self.side_y - 6.0, self.side_w + 12.0, self.side_h + 12.0)
    }
    pub(crate) fn main_panel(&self) -> RECT {
        rect(self.main_x - 6.0, self.main_y - 6.0, self.main_w + 12.0, self.main_h + 12.0)
    }
    pub(crate) fn bar_panel(&self) -> RECT {
        rect(self.bar_x - 26.0, self.bar_y - 24.0, self.bar_w + 52.0, self.bar_h + 44.0)
    }
}


pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> RECT {
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}


pub(crate) fn rect_hit(r: &RECT, x: f32, y: f32) -> bool {
    x >= r.left as f32 && x < r.right as f32 && y >= r.top as f32 && y < r.bottom as f32
}
