//! 底部播放条：封面、曲名、传输控制、进度、音量与缓存。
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
use crate::audio::Audio;
use crate::render::gfx::{GdipCreateFromHDC, GdipDeleteGraphics, GdipSetPixelOffsetMode, GdipSetSmoothingMode, draw_cover, ellipsize, fill_rect_gdi, fill_round, glyph_disc, glyph_heart, glyph_list, glyph_pause, glyph_play, glyph_skip, glyph_speaker, soft_shadow, text, text_right};
use crate::layout::Layout;
use crate::state::State;
use crate::theme::{argb, c_dim, c_mute, c_page, c_text, g_accent, g_bar, g_dim, g_mute, g_text, g_text_a, ga, hov, is_dark, th};
use crate::ui::Hit;


pub(crate) unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let (bx, by, bw, bh) = (l.bar_x, l.bar_y, l.bar_w, l.bar_h);
    soft_shadow(g, bx, by + 2.0, bw, bh, 16.0, 16.0, 70, 3);
    fill_round(g, bx, by, bw, bh, 16.0, g_bar());

    // left: artwork + track info
    let cs = 52.0;
    let cx = bx + 14.0;
    let cy = by + 16.0;
    if let Some(alb) = s.album_of_current() {
        if let Some(c) = s.covers.get(&alb) {
            draw_cover(g, c.img, cx, cy, cs, 10.0);
        } else {
            fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
            glyph_disc(g, cx + cs * 0.5, cy + cs * 0.5, 9.0, g_text_a(46));
        }
    } else {
        fill_round(g, cx, cy, cs, cs, 10.0, hov(16));
    }
    let tx = (cx + cs + 14.0) as i32;
    let tw = (l.play_c().0 - 150.0) as i32 - tx;
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let title = ellipsize(hdc, &t.title, 13, 600, tw);
            text(hdc, &title, tx, (by + 22.0) as i32, c_text(), 13, 600);
            let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
            let artist = ellipsize(hdc, &artist, 11, 400, tw);
            text(hdc, &artist, tx, (by + 42.0) as i32, c_dim(), 11, 400);
        }
    } else {
        text(hdc, "未在播放", tx, (by + 30.0) as i32, c_mute(), 13, 400);
    }

    // centre: transport
    let playing = a.shared.playing.load(Ordering::Relaxed);
    let (pcx, pcy) = l.play_c();
    let (vcx, _) = l.prev_c();
    let (ncx, _) = l.next_c();
    glyph_skip(g, vcx, pcy, 18.0, -1.0,
               if s.hover_btn == 2 || s.pressed_btn == 2 { g_text() } else { g_dim() });
    glyph_skip(g, ncx, pcy, 18.0, 1.0,
               if s.hover_btn == 3 || s.pressed_btn == 3 { g_text() } else { g_dim() });
    fill_round(g, pcx - 19.0, pcy - 19.0, 38.0, 38.0, 19.0,
               if s.pressed_btn == 1 { ga(200, th().accent) }
               else if s.hover_btn == 1 { ga(255, th().accent) } else { g_accent() });
    if playing {
        glyph_pause(g, pcx, pcy, 16.0, argb(255, 0x19, 0x14, 0x0C));
    } else {
        glyph_play(g, pcx + 1.5, pcy, 16.0, argb(255, 0x19, 0x14, 0x0C));
    }

    // right: like, volume, list
    let (vx, vy, vw, vh) = l.volume();
    let hx = vx - 84.0;
    let hy = vy - 1.0;
    glyph_heart(g, hx, hy, 12.0,
                if s.is_current_liked() { g_accent() }
                else if s.hover_btn == 17 || s.pressed_btn == 17 { g_text() }
                else { g_mute() });
    glyph_speaker(g, vx - 16.0, vy - 2.0, 14.0, g_mute());
    fill_round(g, vx, vy, vw, vh, 1.5, argb(38, 255, 255, 255));
    let (lx, ly) = l.list_btn_c();
    glyph_list(g, lx, ly, 12.0,
               if s.hover_btn == 5 || s.pressed_btn == 5 { g_text() } else { g_mute() });
}


/// The 5 Hz slice of the bar: progress fill, clock, volume fill, lyric line.
pub(crate) unsafe fn draw_bar_live(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
    let done = a.shared.frames_out.load(Ordering::Relaxed)
        .saturating_sub(a.shared.track_start.load(Ordering::Relaxed));
    let elapsed = (done / 88_200) as u32;
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };

    let (px, py, pw, ph) = l.progress();
    let fw = (pw * pct).max(0.0);
    fill_round(g, px, py, pw, ph, ph * 0.5, hov(38));
    if fw > 2.0 {
        fill_round(g, px, py, fw, ph, ph * 0.5, g_accent());
        fill_round(g, px + fw - 3.5, py - 2.5, 7.0, 7.0, 3.5, g_text());
    }
    text_right(hdc, &format!("{}:{:02}", elapsed / 60, elapsed % 60),
               (px - 10.0) as i32, (py - 7.0) as i32, c_dim(), 10, 400);
    text(hdc, &format!("{}:{:02}", total / 60, total % 60),
         (px + pw + 10.0) as i32, (py - 7.0) as i32, c_dim(), 10, 400);

    let (vx, vy, vw, vh) = l.volume();
    let vol = a.shared.get_volume();
    fill_round(g, vx, vy, (vw * vol).max(0.0), vh, 1.5, argb(190, 0xE6, 0xE6, 0xEC));
    fill_round(g, vx + vw * vol - 3.5, vy - 3.0, 7.0, vh + 6.0, 3.5, g_text());
    let pct = format!("{}%", (vol * 100.0).round() as i32);
    text_right(hdc, &pct, (vx - 34.0) as i32, (vy - 8.0) as i32, c_mute(), 9, 400);

}


// ---------------------------------------------------------------------------
// Bar cache: everything except the progress row is static per (track, state)
// ---------------------------------------------------------------------------
pub(crate) struct Chrome {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) key: (i32, i32, i32, u8, u8, usize, u8, u8),
}

impl Default for Chrome {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(),
               w: 0, h: 0, key: (0, 0, 0, 0, 0, 0, 0, 0) }
    }
}

impl Chrome {
    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }

    pub(crate) unsafe fn ensure(&mut self, ref_dc: HDC, l: &Layout, s: &State, a: &Audio) {
        let p = l.bar_panel();
        let (w, h) = (p.right - p.left, p.bottom - p.top);
        if w <= 0 || h <= 0 { return; }
        let cover_id = s.album_of_current()
            .and_then(|ai| s.covers.get(&ai))
            .map(|c| c.id).unwrap_or(0);
        let key = (w, h, s.current.map(|i| i as i32).unwrap_or(-1),
                   a.shared.playing.load(Ordering::Relaxed) as u8, s.hover_btn, cover_id,
                   is_dark() as u8, s.is_current_liked() as u8);
        if !self.dc.is_null() && self.key == key { return; }
        if self.dc.is_null() || self.w != w || self.h != h {
            self.release();
            let dc = CreateCompatibleDC(ref_dc);
            if dc.is_null() { return; }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() { DeleteDC(dc); return; }
            let old = SelectObject(dc, bmp as HGDIOBJ);
            *self = Chrome { dc, bmp, old, w, h, key: (0, 0, 0, 0, 0, 0, 0, 0) };
        }
        // bake the page colour, then the bar itself, shifted into cache space
        fill_rect_gdi(self.dc, 0, 0, w, h, c_page());
        let mut local = *l;
        local.bar_x -= p.left as f32;
        local.bar_y -= p.top as f32;
        let mut g: *mut c_void = ptr::null_mut();
        if GdipCreateFromHDC(self.dc, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, 2);
            GdipSetPixelOffsetMode(g, 2);
            draw_bar_chrome(g, self.dc, s, a, &local);
            GdipDeleteGraphics(g);
        }
        self.key = key;
    }
}

/// 底栏左侧：点封面进沉浸页、点红心切收藏。
pub(crate) fn hit_artwork(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    // click the bar artwork to open the immersive page
    {
        let (cx, cy, cs) = (l.bar_x + 14.0, l.bar_y + 16.0, 52.0);
        if x >= cx && x < cx + cs && y >= cy && y < cy + cs { h.btn = 14; }
    }
    // like button, just left of the volume slider
    {
        let (vx, vy, _, _) = l.volume();
        if ((x - (vx - 84.0)).powi(2) + (y - (vy - 1.0)).powi(2)).sqrt() < 15.0 {
            h.btn = 17;
        }
    }
}
/// 底栏中部：播放/上一首/下一首/列表按钮（覆盖式写入）。
pub(crate) fn hit_transport(_s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (lx, ly) = l.list_btn_c();
    if dist(pcx, pcy) < 22.0 { h.btn = 1; }
    else if dist(vcx, vcy) < 18.0 { h.btn = 2; }
    else if dist(ncx, ncy) < 18.0 { h.btn = 3; }
    else if dist(lx, ly) < 16.0 { h.btn = 5; }
}

