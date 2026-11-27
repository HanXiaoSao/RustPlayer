//! 沉浸播放页：模糊背景缓存与歌词滚动。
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
use crate::render::cover::Cover;
use crate::render::gfx::{COVER_PX, GdipCreateFromHDC, GdipDeleteGraphics, GdipDrawImageRectRect, GdipSetInterpolationMode, draw_cover, ellipsize, fill_rect_gdi, fill_round, glyph_pause, glyph_play, glyph_skip, soft_shadow, text, text_right, text_w};
use crate::layout::{Layout, TITLE_H};
use crate::state::State;
use crate::theme::{argb, blend, c_dim, c_mute, c_page, c_text, c_text2, g_accent, g_text, ga, hov, rgb, th};


// ---------------------------------------------------------------------------
// Immersive background: the cover at 1/4 resolution, box-blurred three times
// and stretched over the window. A 1600px artwork would cost 4 MB at full size;
// at 1/4 it is 0.26 MB and, being blurred, indistinguishable.
// ---------------------------------------------------------------------------
pub(crate) struct ImmBg {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) key: usize,
}

impl Default for ImmBg {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0, key: 0 }
    }
}


pub(crate) fn box_blur(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: i32, horizontal: bool) {
    let n = (r * 2 + 1) as u32;
    if horizontal {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let (mut a, mut rr, mut gg, mut bb) = (0u32, 0u32, 0u32, 0u32);
                for k in -r..=r {
                    let sx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                    let c = src[row + sx];
                    bb += c & 0xFF;
                    gg += (c >> 8) & 0xFF;
                    rr += (c >> 16) & 0xFF;
                    a += (c >> 24) & 0xFF;
                }
                dst[row + x] = ((a / n) << 24) | ((rr / n) << 16) | ((gg / n) << 8) | (bb / n);
            }
        }
    } else {
        for y in 0..h {
            for x in 0..w {
                let (mut a, mut rr, mut gg, mut bb) = (0u32, 0u32, 0u32, 0u32);
                for k in -r..=r {
                    let sy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                    let c = src[sy * w + x];
                    bb += c & 0xFF;
                    gg += (c >> 8) & 0xFF;
                    rr += (c >> 16) & 0xFF;
                    a += (c >> 24) & 0xFF;
                }
                dst[y * w + x] = ((a / n) << 24) | ((rr / n) << 16) | ((gg / n) << 8) | (bb / n);
            }
        }
    }
}


impl ImmBg {
    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }

    pub(crate) unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32, cover: Option<&Cover>) {
        let key = cover.map(|c| c.id).unwrap_or(0);
        if !self.dc.is_null() && self.w == w && self.h == h && self.key == key { return; }
        self.release();
        if w <= 0 || h <= 0 { return; }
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
        *self = ImmBg { dc, bmp, old, w, h, key };

        // paint the cover into the small surface, then blur it in place
        if let Some(c) = cover {
            let mut g: *mut c_void = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                GdipSetInterpolationMode(g, 7);
                GdipDrawImageRectRect(g, c.img, 0.0, 0.0, w as f32, h as f32,
                    0.0, 0.0, COVER_PX as f32, COVER_PX as f32, 2,
                    ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
                GdipDeleteGraphics(g);
            }
        } else {
            fill_rect_gdi(dc, 0, 0, w, h, c_page());
        }

        let n = (w as usize) * (h as usize);
        let mut buf: Vec<u32> = Vec::with_capacity(n);
        ptr::copy_nonoverlapping(bits as *const u32, buf.as_mut_ptr(), n);
        buf.set_len(n);
        let mut tmp = vec![0u32; n];
        let r = ((w as f32 * 0.05) as i32).clamp(4, 14);
        for _ in 0..3 {
            box_blur(&buf, &mut tmp, w as usize, h as usize, r, true);
            box_blur(&tmp, &mut buf, w as usize, h as usize, r, false);
        }
        ptr::copy_nonoverlapping(buf.as_ptr() as *const u8, bits as *mut u8, n * 4);
    }

    pub(crate) unsafe fn paint(&self, dst: HDC, w: i32, h: i32) {
        if self.dc.is_null() { return; }
        SetStretchBltMode(dst, COLORONCOLOR);
        StretchBlt(dst, 0, 0, w, h, self.dc, 0, 0, self.w, self.h, SRCCOPY);
    }
}


// ---------------------------------------------------------------------------
// Immersive now-playing page
// ---------------------------------------------------------------------------
pub(crate) const LYR_SLOT: f32 = 46.0;


pub(crate) unsafe fn draw_immersive(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                         l: &Layout, imm: &mut ImmBg) {
    let (w, h) = (l.w, l.h);
    let cover = s.album_of_current().and_then(|ai| s.covers.get(&ai));
    imm.ensure(bb, (w * 0.25) as i32, (h * 0.25) as i32, cover);
    imm.paint(bb, w as i32, h as i32);
    // scrim: the blur must never fight the text
    fill_round(g, 0.0, 0.0, w, h, 0.0,
               argb(th().scrim, th().scrim_rgb.0, th().scrim_rgb.1, th().scrim_rgb.2));

    // ---- left column -----------------------------------------------------
    let cs = (h * 0.40).min(w * 0.24).clamp(170.0, 330.0);
    let cx = w * 0.26;
    let stack = cs + 210.0;
    let top = ((h - stack) * 0.5).max(70.0);

    soft_shadow(g, cx - cs * 0.5, top + 8.0, cs, cs, 12.0, 46.0, 26, 6);
    if let Some(c) = cover {
        draw_cover(g, c.img, cx - cs * 0.5, top, cs, 14.0);
    } else {
        fill_round(g, cx - cs * 0.5, top, cs, cs, 10.0, hov(th().cover_ph));
    }

    let ty = top + cs + 26.0;
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let title = ellipsize(hdc, &t.title, 21, 700, (w * 0.42) as i32);
            let tw = text_w(hdc, &title, 21, 700);
            text(hdc, &title, (cx - tw as f32 * 0.5) as i32, ty as i32, c_text(), 21, 700);
            let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
            let artist = ellipsize(hdc, &artist, 12, 400, (w * 0.42) as i32);
            let aw = text_w(hdc, &artist, 12, 400);
            text(hdc, &artist, (cx - aw as f32 * 0.5) as i32, (ty + 32.0) as i32,
                 c_text2(), 12, 400);
        }
    }

    // progress
    let done = a.shared.frames_out.load(Ordering::Relaxed)
        .saturating_sub(a.shared.track_start.load(Ordering::Relaxed));
    let elapsed = (done / 88_200) as u32;
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let pw = (cs * 1.15).min(w * 0.30);
    let px = cx - pw * 0.5;
    let py = ty + 68.0;
    fill_round(g, px, py, pw, 3.0, 1.5, hov(40));
    if pct > 0.0 {
        fill_round(g, px, py, pw * pct, 3.0, 1.5, g_accent());
        fill_round(g, px + pw * pct - 3.5, py - 2.0, 7.0, 7.0, 3.5, g_text());
    }
    text_right(hdc, &format!("{}:{:02}", elapsed / 60, elapsed % 60),
               (px - 10.0) as i32, (py - 6.0) as i32, c_dim(), 10, 400);
    text(hdc, &format!("{}:{:02}", total / 60, total % 60),
         (px + pw + 10.0) as i32, (py - 6.0) as i32, c_dim(), 10, 400);

    // transport
    let playing = a.shared.playing.load(Ordering::Relaxed);
    let tcy = py + 46.0;
    glyph_skip(g, cx - 74.0, tcy, 20.0, -1.0, ga(200, th().text));
    glyph_skip(g, cx + 74.0, tcy, 20.0, 1.0, ga(200, th().text));
    fill_round(g, cx - 26.0, tcy - 26.0, 52.0, 52.0, 26.0,
               if s.hover_btn == 1 { ga(255, th().accent) } else { g_accent() });
    if playing {
        glyph_pause(g, cx, tcy, 20.0, ga(255, th().on_accent));
    } else {
        glyph_play(g, cx + 2.0, tcy, 20.0, ga(255, th().on_accent));
    }

    // ---- lyrics column ---------------------------------------------------
    let lx = w * 0.50;
    let lw = (w - lx - 56.0).max(160.0);
    let mid_y = h * 0.50;

    if s.lrc.is_empty() {
        let txt = "暂无歌词";
        let tw = text_w(hdc, txt, 15, 400);
        text(hdc, txt, (lx + lw * 0.5 - tw as f32 * 0.5) as i32, (mid_y - 10.0) as i32,
             c_mute(), 15, 400);
        return;
    }

    let target = -(s.lrc_idx.max(0) as f32) * LYR_SLOT;
    let delta = target - s.lrc_y;
    if delta.abs() > 0.4 {
        s.lrc_y += delta * 0.15;
        s.anim = true;
    } else {
        s.lrc_y = target;
        s.anim = false;
    }

    let top_i = (((TITLE_H - mid_y - s.lrc_y) / LYR_SLOT).floor() as i32).max(0);
    let bot_i = (((h - mid_y - s.lrc_y) / LYR_SLOT).ceil() as i32)
        .min(s.lrc.len() as i32 - 1);
    for i in top_i..=bot_i {
        let y = mid_y + i as f32 * LYR_SLOT + s.lrc_y;
        if y < TITLE_H + 10.0 || y > h - 6.0 { continue; }
        let diff = (i - s.lrc_idx).abs();
        let (px_size, weight) = match diff {
            0 => (27, 600),
            1 => (21, 400),
            2 => (18, 400),
            _ => (17, 400),
        };
        let line = &s.lrc[i as usize].1;
        let tw = text_w(hdc, line, px_size, weight) as f32;
        // distance reads as a fade into the blurred backdrop, never as a hard cut
        let col = match diff {
            0 => c_text(),
            1 => rgb(blend(th().text2, th().page, 0.14)),
            2 => rgb(blend(th().text2, th().page, 0.42)),
            _ => rgb(blend(th().text2, th().page, 0.66)),
        };
        text(hdc, line, (lx + lw * 0.5 - tw * 0.5) as i32, (y - px_size as f32 * 0.6) as i32,
             col, px_size, weight);
    }
}
