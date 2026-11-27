//! 内容区：库头、网格、列表、搜索结果、设置页、A-Z、滚动条。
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
use crate::render::gfx::{COVER_RADIUS, GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipResetClip, GdipSetClipRect, draw_cover, ellipse_path, ellipsize, fill_round, glyph_chevron, glyph_disc, glyph_heart, glyph_play, glyph_sequence, glyph_shuffle, soft_shadow, text, text_right, text_w};
use crate::layout::{Layout, rect, rect_hit};
use crate::state::{Mode, PlayMode, SortKey, State, View};
use crate::theme::{c_accent, c_dim, c_faint, c_mute, c_text, c_text2, g_accent, g_dim, g_mute, g_text, g_text_a, ga, hov, is_dark, rgb, shadow_col, th};
use crate::ui::Hit;


/// Two segments, two jobs: the round icon only switches the mode, the label is
/// the play-all action for whatever is on screen right now.
pub(crate) unsafe fn draw_play_mode(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if s.visible_tracks().is_empty() {
        return;
    }
    let on_accent = ga(255, th().on_accent);
    let fill = |id: u8| {
        if s.pressed_btn == id {
            ga(170, th().accent)
        } else if s.hover_btn == id {
            ga(255, th().accent)
        } else {
            ga(228, th().accent)
        }
    };

    let b = l.play_mode_icon();
    let (bx, by) = (b.left as f32, b.top as f32);
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    fill_round(g, bx, by, bw, bh, bh * 0.5, fill(25));
    match s.play_mode {
        PlayMode::Shuffle => glyph_shuffle(g, bx + bw * 0.5, by + bh * 0.5, 7.0, on_accent),
        PlayMode::Sequential => glyph_sequence(g, bx + bw * 0.5, by + bh * 0.5, 7.0, on_accent),
    }

    let t = l.play_mode_label();
    let (tx, ty) = (t.left as f32, t.top as f32);
    let (tw, lh) = ((t.right - t.left) as f32, (t.bottom - t.top) as f32);
    fill_round(g, tx, ty, tw, lh, lh * 0.5, fill(27));
    let label = match s.play_mode {
        PlayMode::Shuffle => "全部随机播放",
        PlayMode::Sequential => "全部顺序播放",
    };
    let lw = text_w(hdc, label, 11, 600) as f32;
    text(hdc, label, (tx + (tw - lw) * 0.5) as i32, (ty + 7.0) as i32, on_accent, 11, 600);
}


pub(crate) unsafe fn draw_library_header(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
                                title: &str, sub: &str) {
    let title_max = (l.main_x + 168.0) as i32 - (l.main_x as i32 + 4);
    let title = ellipsize(hdc, title, 22, 700, title_max.max(80));
    let sub = ellipsize(hdc, sub, 11, 400, title_max.max(80));
    text(hdc, &title, (l.main_x + 4.0) as i32, (l.main_y + 6.0) as i32, c_text(), 22, 700);
    text(hdc, &sub, (l.main_x + 4.0) as i32, (l.main_y + 42.0) as i32, c_mute(), 11, 400);

    draw_play_mode(g, hdc, s, l);

    // view mode toggle: four squares / three lines
    {
        let t = l.toggle_btn();
        let hot = s.hover_btn == 6;
        let press = s.pressed_btn == 6;
        fill_round(g, t.left as f32, t.top as f32, (t.right - t.left) as f32,
                   (t.bottom - t.top) as f32, 8.0,
                   if press { hov(34) } else if hot { hov(22) } else { hov(12) });
        let cx = (t.left + t.right) as f32 * 0.5;
        let cy = (t.top + t.bottom) as f32 * 0.5;
        let icol = if hot { g_text() } else { g_dim() };
        match s.mode {
            Mode::Grid => {
                for dy in [-1.0f32, 1.0] {
                    for dx in [-1.0f32, 1.0] {
                        fill_round(g, cx + dx * 5.0 - 2.5, cy + dy * 5.0 - 2.5, 5.0, 5.0, 1.5, icol);
                    }
                }
            }
            Mode::List => {
                for i in 0..3 {
                    fill_round(g, cx - 6.0, cy - 5.0 + i as f32 * 5.0, 12.0, 1.8, 0.9, icol);
                }
            }
        }
    }

    // sort button: current key + caret
    let b = l.sort_btn();
    let bhot = s.hover_btn == 7 || s.menu_open;
    let bpress = s.pressed_btn == 7;
    fill_round(g, b.left as f32, b.top as f32, (b.right - b.left) as f32,
               (b.bottom - b.top) as f32, 8.0,
               if bpress { hov(34) } else if bhot { hov(22) } else { hov(12) });
    text(hdc, &format!("排序：{}", s.sort.label()), b.left + 12, (b.top as f32 + 8.0) as i32,
         if bhot { c_text() } else { c_dim() }, 11, 400);
    // caret
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(g_dim(), 1.4, 2, &mut pen) == 0 && !pen.is_null() {
        let ax = (b.right - 18) as f32;
        let ay = b.top as f32 + 13.0;
        GdipDrawLine(g, pen, ax - 4.0, ay, ax, ay + 4.0);
        GdipDrawLine(g, pen, ax, ay + 4.0, ax + 4.0, ay);
        GdipDeletePen(pen);
    }
}


pub(crate) unsafe fn draw_menu(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.menu_open { return; }
    let m = l.menu_rect();
    let (mx, my) = (m.left as f32, m.top as f32);
    let (mw, mh) = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
    soft_shadow(g, mx, my, mw, mh, 10.0, 10.0, 70, 3);
    fill_round(g, mx, my, mw, mh, 10.0, ga(255, th().menu));
    for (i, key) in SortKey::all().iter().enumerate() {
        let r = l.menu_item(i);
        let hot = s.hover_menu == Some(i);
        if hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 7.0, hov(th().chip_a));
        }
        let active = s.sort == *key;
        text(hdc, key.label(), r.left + 14, (r.top as f32 + 9.0) as i32,
             if active { c_accent() } else if hot { c_text() } else { c_text2() },
             11, if active { 600 } else { 400 });
        if active {
            fill_round(g, (r.left + 2) as f32, r.top as f32 + 15.0, 3.0, 3.0, 1.5,
                       g_accent());
        }
    }
}


pub(crate) unsafe fn draw_main(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.search_query.is_empty() {
        draw_search(g, hdc, s, l);
        return;
    }
    match s.view {
        View::Settings => draw_settings(g, hdc, s, l),
        View::Library if s.mode == Mode::Grid => draw_grid(g, hdc, s, l),
        _ => draw_track_list(g, hdc, s, l),
    }
    if matches!(s.view, View::Library | View::AllSongs | View::Recent) {
        draw_locate(g, s, l);
    }
}


/// Nothing scanned yet: one clear action instead of an empty grid.
pub(crate) unsafe fn draw_empty_library(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let mid = l.main_y + l.head_h + (l.main_h - l.head_h) * 0.5;
    let cx = l.main_x + l.main_w * 0.5;

    fill_round(g, cx - 30.0, mid - 122.0, 60.0, 60.0, 30.0, hov(th().chip_a));
    glyph_disc(g, cx, mid - 92.0, 13.0, g_mute());

    let t = "还没有音乐";
    let tw = text_w(hdc, t, 17, 600) as f32;
    text(hdc, t, (cx - tw * 0.5) as i32, (mid - 46.0) as i32, c_text(), 17, 600);

    let hint = if s.folder_filter.is_some() {
        "这个文件夹里没有音乐"
    } else if s.cfg.folders.is_empty() {
        "选一个存放 FLAC 的文件夹，扫一遍就能听了"
    } else {
        "这些文件夹里没有找到 .flac 文件"
    };
    let hw = text_w(hdc, hint, 11, 400) as f32;
    text(hdc, hint, (cx - hw * 0.5) as i32, (mid - 18.0) as i32, c_mute(), 11, 400);

    let b = l.empty_add_btn();
    let hot = s.hover_btn == 20;
    let press = s.pressed_btn == 20;
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    fill_round(g, b.left as f32, b.top as f32, bw, bh, bh * 0.5,
               if press { ga(190, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(236, th().accent) });
    let (pcx, pcy) = (b.left as f32 + 26.0, b.top as f32 + bh * 0.5);
    fill_round(g, pcx - 5.0, pcy - 1.0, 10.0, 2.0, 1.0, ga(255, th().on_accent));
    fill_round(g, pcx - 1.0, pcy - 5.0, 2.0, 10.0, 1.0, ga(255, th().on_accent));
    text(hdc, "添加音乐文件夹", b.left + 40, (b.top as f32 + 12.0) as i32,
         ga(255, th().on_accent), 11, 600);
}


pub(crate) unsafe fn draw_grid(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let sub = format!("{} 张专辑  ·  {} 首歌", s.album_order.len(), s.order.len());
    let title = s.library_title();
    draw_library_header(g, hdc, s, l, &title, &sub);
    if s.album_order.is_empty() {
        draw_empty_library(g, hdc, s, l);
        return;
    }

    GdipSetClipRect(g, l.main_x - 4.0, l.grid_y() - 6.0, l.main_w + 8.0,
                    l.grid_view_h() + 12.0, 1);

    let scroll = s.scroll_grid.clamp(0.0, s.grid_max_scroll(l));
    let order = &s.album_order;

    for (slot, &ai) in order.iter().enumerate() {
        let Some(alb) = s.albums.get(ai) else { continue };
        let (x, y) = l.card_pos(slot, scroll);
        if y > l.grid_y() + l.grid_view_h() + 10.0 || y + l.card_h < l.grid_y() - 10.0 { continue; }
        let cw = l.card_w;
        let hover = s.hover_card == Some(ai);

        if hover {
            fill_round(g, x - 6.0, y - 6.0, cw + 12.0, cw + 12.0, 16.0, hov(th().chip_a));
        }
        fill_round(g, x, y + 5.0, cw, cw, COVER_RADIUS, shadow_col());
        if let Some(c) = s.covers.get(&ai) {
            draw_cover(g, c.img, x, y, cw, COVER_RADIUS);
        } else {
            fill_round(g, x, y, cw, cw, COVER_RADIUS, hov(th().chip_a));
            glyph_disc(g, x + cw * 0.5, y + cw * 0.5, 18.0, g_text_a(60));
        }

        let playing = s.album_of_current() == Some(ai);
        let tw = (cw - if playing { 14.0 } else { 0.0 }) as i32;
        let name = ellipsize(hdc, &alb.name, 13, 600, tw);
        text(hdc, &name, x as i32, (y + cw + 10.0) as i32,
             if hover || playing { c_text() } else { c_text2() }, 13, 600);
        let artist = ellipsize(hdc, &alb.artist, 11, 400, cw as i32);
        text(hdc, &artist, x as i32, (y + cw + 28.0) as i32,
             if playing { c_mute() } else { c_mute() }, 11, 400);
        if playing {
            fill_round(g, x + cw - 9.0, y + cw + 14.0, 6.0, 6.0, 3.0, g_accent());
        }
        // hover: a play affordance, so a click is obviously "play this album"
        if hover {
            let r = 17.0;
            let (bcx, bcy) = (x + cw - r - 8.0, y + cw - r - 8.0);
            fill_round(g, bcx - r, bcy - r + 1.5, r * 2.0, r * 2.0, r, shadow_col());
            fill_round(g, bcx - r, bcy - r, r * 2.0, r * 2.0, r, g_accent());
            glyph_play(g, bcx + 1.5, bcy, 12.0, ga(255, th().on_accent));
        }
    }
    GdipResetClip(g);
    draw_scrollbar(g, l, l.grid_y(), l.grid_view_h(), scroll, s.grid_max_scroll(l),
                   s.grid_content_h(l));
    draw_az_rail(g, hdc, s, l, View::Library, true);
}


/// Flat table used by every song list. Only the rows inside the viewport are
/// drawn: 100 tracks cost the same as 8.
pub(crate) unsafe fn draw_table(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, top: f32) {
    let rows = s.table_rows();
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.main_x + 4.0;
    let w = l.main_w - 8.0;

    text(hdc, "歌曲", tx as i32, (top + 10.0) as i32, c_mute(), 10, 600);
    text(hdc, "歌手", ax as i32, (top + 10.0) as i32, c_mute(), 10, 600);
    text(hdc, "专辑", alx as i32, (top + 10.0) as i32, c_mute(), 10, 600);
    text_right(hdc, "时长", right as i32, (top + 10.0) as i32, c_mute(), 10, 600);

    let list_top = top + 38.0;
    let view_h = (l.main_h - (list_top - l.main_y) - 4.0).max(60.0);
    let content = rows.len() as f32 * l.row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll);

    if rows.is_empty() {
        let msg = match s.view {
            View::Recent => "还没有播放记录",
            _ => "还没有音乐，点左下角「设置」添加文件夹",
        };
        text(hdc, msg, (l.main_x + 4.0) as i32, (list_top + 20.0) as i32,
             c_mute(), 13, 400);
        return;
    }

    GdipSetClipRect(g, l.main_x - 4.0, list_top - 6.0, l.main_w + 8.0, view_h + 12.0, 1);
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= rows.len() { break; }
        let ti = rows[i];
        let y = list_top + i as f32 * l.row_h - scroll;
        if y + l.row_h < list_top - l.row_h { continue; }
        let is_cur = Some(ti) == s.current;
        let hover = s.hover_row == Some(i);
        let picked = s.selected == Some(ti);
        let held = s.pressed_row == Some(i);
        let t = &s.tracks[ti];

        if is_cur {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().sel_a));
        } else if held {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().chip_a + 8));
        } else if picked {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().chip_a + 4));
        } else if hover {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().hover_a));
        }

        let mid = (y + l.row_h * 0.5) as i32;
        if is_cur {
            fill_round(g, x0 + 14.0, (mid - 3) as f32, 6.0, 6.0, 3.0, g_accent());
        } else {
            text(hdc, &format!("{}", i + 1), (x0 + 14.0) as i32, mid - 8,
                 c_faint(), 11, 400);
        }

        let title_col = if is_cur { c_accent() } else { c_text2() };
        let title = ellipsize(hdc, &t.title, 13, if is_cur { 600 } else { 400 },
                              (ax - tx - 12.0) as i32);
        text(hdc, &title, tx as i32, mid - 9, title_col, 13, if is_cur { 600 } else { 400 });

        let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
        let artist = ellipsize(hdc, &artist, 11, 400, (alx - ax - 12.0) as i32);
        text(hdc, &artist, ax as i32, mid - 7, if is_cur { c_dim() } else { c_mute() },
             11, 400);

        let album = if t.album.is_empty() { "未知专辑".to_string() } else { t.album.clone() };
        let album = ellipsize(hdc, &album, 11, 400, (right - alx - 100.0) as i32);
        text(hdc, &album, alx as i32, mid - 7, c_mute(), 11, 400);

        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right(hdc, &dur, right as i32, mid - 7,
                   if is_cur { c_accent() } else { c_mute() }, 11, 400);

        // heart between album and duration: always lit once liked, ghosted on
        // hover so an unloved row still shows the affordance
        let hcx = right - 52.0;
        let hcy = y + l.row_h * 0.5;
        if s.is_liked(ti) {
            glyph_heart(g, hcx, hcy, 8.0, g_accent());
        } else if hover {
            glyph_heart(g, hcx, hcy, 8.0, g_text_a(56));
        }
    }
    GdipResetClip(g);
}


pub(crate) unsafe fn draw_track_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let y = l.main_y + 8.0;
    match s.view {
        View::Album(ai) => {
            let alb = &s.albums[ai];
            glyph_chevron(g, l.main_x + 12.0, y + 18.0, 10.0, -1.0, g_dim());
            let x0 = l.main_x + 28.0;
            let cs = 64.0;
            if let Some(c) = s.covers.get(&ai) {
                draw_cover(g, c.img, x0, y, cs, 10.0);
            } else {
                fill_round(g, x0, y, cs, cs, COVER_RADIUS, hov(th().chip_a));
            }
            let tx = (x0 + cs + 16.0) as i32;
            let name = ellipsize(hdc, &alb.name, 20, 700,
                                 (l.main_x + l.main_w - 130.0) as i32 - tx);
            text(hdc, &name, tx, y as i32 + 6, c_text(), 20, 700);
            text(hdc, &format!("{}  ·  {} 首", alb.artist, alb.tracks.len()),
                 tx, y as i32 + 38, c_dim(), 11, 400);

            let pw = 96.0;
            let px = l.main_x + l.main_w - pw - 8.0;
            fill_round(g, px, y + 14.0, pw, 34.0, 17.0,
                       if s.pressed_btn == 4 { ga(200, th().accent) }
                       else if s.hover_btn == 4 { ga(255, th().accent) } else { g_accent() });
            glyph_play(g, px + 26.0, y + 31.0, 11.0, ga(255, th().on_accent));
            text(hdc, "播放全部", (px + 40.0) as i32, (y + 23.0) as i32,
                 rgb(th().on_accent), 11, 600);
        }
        View::AllSongs => draw_library_header(g, hdc, s, l, "全部歌曲",
                                              &format!("{} 首歌", s.tracks.len())),
        View::Recent => draw_library_header(g, hdc, s, l, "最近播放",
                                            &format!("{} 首", s.recent.len())),
        View::Library => {
            let title = s.library_title();
            draw_library_header(g, hdc, s, l, &title,
                &format!("{} 张专辑  ·  {} 首歌", s.album_order.len(), s.order.len()))
        }
        View::Settings => return,
    }
    if s.view == View::Library && s.order.is_empty() {
        draw_empty_library(g, hdc, s, l);
        return;
    }
    draw_table(g, hdc, s, l, l.table_top(s.view));
    let lb_top = l.list_top(s.view);
    let lb_h = l.list_view_h(s.view);
    let lb_content = s.order.len() as f32 * l.row_h;
    let lb_max = (lb_content - lb_h).max(0.0);
    draw_scrollbar(g, l, lb_top, lb_h, s.scroll_list.clamp(0.0, lb_max), lb_max, lb_content);
    draw_az_rail(g, hdc, s, l, s.view, false);
}


/// Settings: where the library comes from. Folder rows are the only state here.
/// Thin track + proportional thumb on the right edge of the content area.
pub(crate) unsafe fn draw_scrollbar(g: *mut c_void, l: &Layout, top: f32, view_h: f32,
                         scroll: f32, max: f32, content: f32) {
    if max <= 0.5 || content <= view_h + 1.0 {
        return;
    }
    let x = l.main_x + l.main_w - 7.0;
    fill_round(g, x, top, 3.0, view_h, 1.5, hov(12));
    let ratio = (view_h / content).clamp(0.06, 1.0);
    let thumb = (view_h * ratio).max(30.0);
    let travel = (view_h - thumb).max(1.0);
    let y = top + travel * (scroll / max).clamp(0.0, 1.0);
    fill_round(g, x, y, 3.0, thumb, 1.5, hov(if is_dark() { 80 } else { 70 }));
}


/// Floating "jump to the playing track" button.
pub(crate) unsafe fn draw_locate(g: *mut c_void, s: &State, l: &Layout) {
    if s.current.is_none() {
        return;
    }
    let b = l.locate_btn();
    let (bx, by) = (b.left as f32, b.top as f32);
    let hot = s.hover_btn == 29;
    let press = s.pressed_btn == 29;
    soft_shadow(g, bx, by + 2.0, 34.0, 34.0, 17.0, 12.0, 60, 3);
    fill_round(g, bx, by, 34.0, 34.0, 17.0,
               if press { ga(200, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(255, th().bar) });
    let (cx, cy) = (bx + 17.0, by + 17.0);
    let col = if hot { ga(255, th().on_accent) } else { g_dim() };
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(col, 1.4, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let p = ellipse_path(cx - 5.0, cy - 5.0, 10.0, 10.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx - 10.5, cy, cx - 6.5, cy);
    GdipDrawLine(g, pen, cx + 6.5, cy, cx + 10.5, cy);
    GdipDrawLine(g, pen, cx, cy - 10.5, cx, cy - 6.5);
    GdipDrawLine(g, pen, cx, cy + 6.5, cx, cy + 10.5);
    GdipDeletePen(pen);
}


/// Scroll whatever surface is visible so the playing track sits in the middle.
/// If a folder filter hides it, the filter is dropped first.
pub(crate) fn locate_current(s: &mut State, l: &Layout) {
    let Some(cur) = s.current else { return };
    if s.view == View::Library && s.mode == Mode::Grid {
        if let Some(ai) = s.tracks.get(cur).map(|t| t.album_idx) {
            if let Some(slot) = s.album_order.iter().position(|&x| x == ai) {
                let row = slot / l.cols;
                let max = s.grid_max_scroll(l);
                s.scroll_grid = (row as f32 * (l.card_h + l.gap_y)).clamp(0.0, max);
                return;
            }
        }
    }
    if let Some(pos) = s.order.iter().position(|&x| x == cur) {
        let view_h = l.list_view_h(s.view);
        let max = (s.order.len() as f32 * l.row_h - view_h).max(0.0);
        let target = pos as f32 * l.row_h - view_h * 0.5 + l.row_h * 0.5;
        s.scroll_list = target.clamp(0.0, max);
        return;
    }
    if s.folder_filter.is_some() {
        s.set_folder_filter(None);
        locate_current(s, l);
    }
}


pub(crate) const AZ_LETTERS: [&str; 27] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
    "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "#",
];


pub(crate) fn az_index(c: char) -> usize {
    if c == '#' {
        26
    } else {
        (c as u8).wrapping_sub(b'A') as usize
    }
}


/// Which letters actually exist in what is on screen right now.
pub(crate) fn az_available(s: &State, grid: bool) -> [bool; 27] {
    let mut avail = [false; 27];
    if grid {
        for &ai in &s.album_order {
            avail[az_index(s.album_letter(ai))] = true;
        }
    } else {
        for &ti in &s.order {
            avail[az_index(s.letter_of(ti))] = true;
        }
    }
    avail
}


pub(crate) unsafe fn draw_az_rail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, view: View, grid: bool) {
    let avail = az_available(s, grid);
    let area = l.az_area(view, grid);
    let n = AZ_LETTERS.len();
    if (area.bottom - area.top) < 200 {
        return;
    }
    for i in 0..n {
        let slot = l.az_slot(area, i, n);
        let hot = s.hover_letter == Some(i) && avail[i];
        if hot {
            fill_round(g, slot.left as f32 + 2.0, slot.top as f32 + 0.5, 14.0,
                       (slot.bottom - slot.top) as f32 - 1.0, 6.0, hov(20));
        }
        let col = if !avail[i] {
            c_faint()
        } else if hot {
            c_accent()
        } else {
            c_dim()
        };
        let label = AZ_LETTERS[i];
        let tw = text_w(hdc, label, 9, 600) as f32;
        text(hdc, label, (slot.left as f32 + 9.0 - tw * 0.5) as i32,
             (slot.top as f32 + 3.0) as i32, col, 9, 600);
    }
}


/// Scroll to the first row whose key starts with the letter; no-op when the
/// letter has no rows (the rail greys those out too).
pub(crate) fn az_jump(s: &mut State, l: &Layout, view: View, grid: bool, idx: usize) {
    let target = AZ_LETTERS[idx].chars().next().unwrap_or('#');
    if grid {
        let hit = s.album_order.iter().position(|&ai| s.album_letter(ai) == target);
        if let Some(slot) = hit {
            let row = slot / l.cols;
            let max = s.grid_max_scroll(l);
            s.scroll_grid = (row as f32 * (l.card_h + l.gap_y)).clamp(0.0, max);
        }
    } else {
        let hit = s.order.iter().position(|&ti| s.letter_of(ti) == target);
        if let Some(pos) = hit {
            let max = (s.order.len() as f32 * l.row_h - l.list_view_h(view)).max(0.0);
            s.scroll_list = (pos as f32 * l.row_h).clamp(0.0, max);
        }
    }
}


/// Global search results: one flat list across every folder.
pub(crate) unsafe fn draw_search(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let res = s.search_results();
    let title = format!("搜索 \u{201c}{}\u{201d}", s.search_query);
    let sub = if res.is_empty() {
        "没有匹配的歌曲  ·  换个关键词试试".to_string()
    } else {
        format!("{} 个结果  ·  跨全部文件夹", res.len())
    };
    let title_max = (l.main_x + 168.0) as i32 - (l.main_x as i32 + 4);
    let title = ellipsize(hdc, &title, 22, 700, title_max.max(80));
    let sub = ellipsize(hdc, &sub, 11, 400, title_max.max(80));
    text(hdc, &title, (l.main_x + 4.0) as i32, (l.main_y + 6.0) as i32, c_text(), 22, 700);
    text(hdc, &sub, (l.main_x + 4.0) as i32, (l.main_y + 42.0) as i32, c_mute(), 11, 400);
    draw_play_mode(g, hdc, s, l);

    let (tx, ax, alx, right) = l.cols();
    let top = l.list_top(View::Library);
    let view_h = l.list_view_h(View::Library);
    let hdr = l.table_top(View::Library) + 10.0;
    text(hdc, "歌曲", tx as i32, hdr as i32, c_mute(), 10, 600);
    text(hdc, "歌手", ax as i32, hdr as i32, c_mute(), 10, 600);
    text(hdc, "专辑", alx as i32, hdr as i32, c_mute(), 10, 600);
    text_right(hdc, "时长", right as i32, hdr as i32, c_mute(), 10, 600);

    if res.is_empty() {
        return;
    }

    let content = res.len() as f32 * l.row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll);
    let x0 = l.main_x + 4.0;
    let w = l.main_w - 8.0;

    GdipSetClipRect(g, l.main_x - 4.0, top - 6.0, l.main_w + 8.0, view_h + 12.0, 1);
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= res.len() {
            break;
        }
        let ti = res[i];
        let y = top + i as f32 * l.row_h - scroll;
        let is_cur = Some(ti) == s.current;
        let hover = s.hover_row == Some(i);
        let picked = s.selected == Some(ti);
        let held = s.pressed_row == Some(i);
        let t = &s.tracks[ti];

        if is_cur {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().sel_a));
        } else if held {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().chip_a + 8));
        } else if picked {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().chip_a + 4));
        } else if hover {
            fill_round(g, x0, y + 3.0, w, l.row_h - 6.0, 10.0, hov(th().hover_a));
        }
        let mid = (y + l.row_h * 0.5) as i32;
        if is_cur {
            fill_round(g, x0 + 14.0, (mid - 3) as f32, 6.0, 6.0, 3.0, g_accent());
        } else {
            text(hdc, &format!("{}", i + 1), (x0 + 14.0) as i32, mid - 8, c_faint(), 11, 400);
        }

        let title = ellipsize(hdc, &t.title, 13, if is_cur { 600 } else { 400 },
                              (ax - tx - 12.0) as i32);
        text(hdc, &title, tx as i32, mid - 9,
             if is_cur { c_accent() } else { c_text2() }, 13,
             if is_cur { 600 } else { 400 });

        let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
        let artist = ellipsize(hdc, &artist, 11, 400, (alx - ax - 12.0) as i32);
        text(hdc, &artist, ax as i32, mid - 7,
             if is_cur { c_dim() } else { c_mute() }, 11, 400);

        let album = if t.album.is_empty() { "未知专辑".to_string() } else { t.album.clone() };
        let album = ellipsize(hdc, &album, 11, 400, (right - alx - 100.0) as i32);
        text(hdc, &album, alx as i32, mid - 7, c_mute(), 11, 400);

        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right(hdc, &dur, right as i32, mid - 7,
                   if is_cur { c_accent() } else { c_mute() }, 11, 400);

        if s.is_liked(ti) {
            glyph_heart(g, right - 52.0, y + l.row_h * 0.5, 8.0, g_accent());
        } else if hover {
            glyph_heart(g, right - 52.0, y + l.row_h * 0.5, 8.0, g_text_a(56));
        }
    }
    GdipResetClip(g);
    draw_scrollbar(g, l, top, view_h, scroll, max_scroll, content);
}


pub(crate) unsafe fn draw_settings(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    text(hdc, "设置", (l.main_x + 4.0) as i32, (l.main_y + 6.0) as i32, c_text(), 22, 700);
    text(hdc, "音乐库位置  ·  自动扫描本机的 FLAC", (l.main_x + 4.0) as i32,
         (l.main_y + 42.0) as i32, c_mute(), 11, 400);

    // primary: add a folder
    let b = l.settings_add_btn();
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    let hot = s.hover_btn == 20;
    let press = s.pressed_btn == 20;
    fill_round(g, b.left as f32, b.top as f32, bw, bh, bh * 0.5,
               if press { ga(190, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(236, th().accent) });
    let (pcx, pcy) = (b.left as f32 + 24.0, b.top as f32 + bh * 0.5);
    fill_round(g, pcx - 5.0, pcy - 1.0, 10.0, 2.0, 1.0, ga(255, th().on_accent));
    fill_round(g, pcx - 1.0, pcy - 5.0, 2.0, 10.0, 1.0, ga(255, th().on_accent));
    text(hdc, "添加音乐文件夹", b.left + 38, (b.top as f32 + 11.0) as i32,
         ga(255, th().on_accent), 11, 600);

    // secondary: rescan
    let r2 = l.settings_rescan_btn();
    let (rw, rh) = ((r2.right - r2.left) as f32, (r2.bottom - r2.top) as f32);
    let r2hot = s.hover_btn == 22;
    let r2press = s.pressed_btn == 22;
    fill_round(g, r2.left as f32, r2.top as f32, rw, rh, rh * 0.5,
               if r2press { hov(36) } else if r2hot { hov(26) } else { hov(14) });
    text(hdc, "重新扫描", r2.left + 20, (r2.top as f32 + 11.0) as i32,
         if r2hot { c_text() } else { c_text2() }, 11, 600);

    text(hdc, "已添加的文件夹", (l.main_x + 4.0) as i32, (l.main_y + 152.0) as i32,
         c_faint(), 10, 600);

    if s.cfg.folders.is_empty() {
        text(hdc, "还没有添加任何文件夹", (l.main_x + 4.0) as i32,
             (l.main_y + 182.0) as i32, c_mute(), 12, 400);
        text(hdc, "添加后立即扫描；文件夹会写进配置，下次启动自动恢复曲库",
             (l.main_x + 4.0) as i32, (l.main_y + 206.0) as i32, c_faint(), 11, 400);
    }

    for (i, folder) in s.cfg.folders.iter().take(8).enumerate() {
        let r = l.settings_row(i);
        let (rw2, rh2) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        fill_round(g, r.left as f32, r.top as f32, rw2, rh2, 10.0, hov(12));

        // folder mark: tab + body
        let fx = r.left as f32 + 20.0;
        let fy = (r.top + r.bottom) as f32 * 0.5;
        fill_round(g, fx - 7.0, fy - 6.0, 5.0, 4.0, 1.5, g_dim());
        fill_round(g, fx - 7.0, fy - 4.0, 14.0, 10.0, 2.0, g_dim());

        let text_w_max = (rw2 - 92.0).max(60.0) as i32;
        let name = ellipsize(hdc, folder, 11, 400, text_w_max);
        text(hdc, &name, r.left + 36, (r.top as f32 + 13.0) as i32, c_text2(), 11, 400);

        // remove
        let x = l.settings_remove(i);
        let xhot = s.hover_folder == Some(i);
        if xhot {
            fill_round(g, x.left as f32, x.top as f32, 24.0, 24.0, 6.0, hov(24));
        }
        let (xcx, xcy) = ((x.left + x.right) as f32 * 0.5, (x.top + x.bottom) as f32 * 0.5);
        let xcol = if xhot { g_text() } else { g_mute() };
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(xcol, 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, xcx - 4.0, xcy - 4.0, xcx + 4.0, xcy + 4.0);
            GdipDrawLine(g, pen, xcx + 4.0, xcy - 4.0, xcx - 4.0, xcy + 4.0);
            GdipDeletePen(pen);
        }
    }

    // footer: what the scan actually found
    let stat = format!("当前曲库：{} 首歌  ·  {} 张专辑", s.tracks.len(), s.albums.len());
    let fy = (l.main_y + l.main_h - 28.0).max(l.main_y + 220.0);
    text(hdc, &stat, (l.main_x + 4.0) as i32, fy as i32, c_faint(), 10, 400);
}

/// 内容区工具栏：专辑页播放全部、视图切换、排序、菜单。
pub(crate) fn hit_toolbar(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if let View::Album(_) = s.view {
        let pill = rect(l.main_x + l.main_w - 104.0, l.main_y + 22.0, 96.0, 34.0);
        if rect_hit(&pill, x, y) { h.btn = 4; }
    }

    // toolbar is only present when the header is a library header
    if !matches!(s.view, View::Album(_) | View::Settings) {
        if rect_hit(&l.toggle_btn(), x, y) { h.btn = 6; }
        else if rect_hit(&l.sort_btn(), x, y) { h.btn = 7; }
    }
    if s.menu_open {
        for i in 0..4 {
            if rect_hit(&l.menu_item(i), x, y) { h.menu = Some(i); h.btn = 0; }
        }
        return true;
    }
    false
}
/// 内容区头部：播放模式两段按钮。
pub(crate) fn hit_mode(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // the transport pills are drawn on every content header, results included
    if !s.visible_tracks().is_empty()
        && (!s.search_query.trim().is_empty()
            || matches!(s.view, View::Library | View::AllSongs | View::Recent)) {
        if rect_hit(&l.play_mode_icon(), x, y) {
            h.btn = 25;
            return true;
        }
        if rect_hit(&l.play_mode_label(), x, y) {
            h.btn = 27;
            return true;
        }
    }
    false
}
/// 搜索结果行：整行点击与行尾红心。
pub(crate) fn hit_search(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // search results own the main area whenever a query is applied
    if !s.search_query.is_empty() {
        let n = s.search_results().len();
        let top = l.list_top(View::Library);
        let max = (n as f32 * l.row_h - l.list_view_h(View::Library)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max);
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let i = ((y - top + scroll) / l.row_h).floor();
            if i >= 0.0 && (i as usize) < n {
                h.row = Some(i as usize);
                let (_, _, _, right) = l.cols();
                if (x - (right - 52.0)).abs() < 15.0 {
                    h.heart = Some(i as usize);
                }
            }
        }
        return true;
    }
    false
}
/// 设置页：添加文件夹、重新扫描、移除文件夹。
pub(crate) fn hit_settings(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // the settings page owns the main area: no rows, no cards
    if s.view == View::Settings {
        if rect_hit(&l.settings_add_btn(), x, y) {
            h.btn = 20;
        } else if rect_hit(&l.settings_rescan_btn(), x, y) {
            h.btn = 22;
        }
        for i in 0..s.cfg.folders.len().min(8) {
            if rect_hit(&l.settings_remove(i), x, y) { h.folder = Some(i); }
        }
        return true;
    }
    false
}
/// 右侧 A-Z 索引条（灰字母也吞点击）。
pub(crate) fn hit_az(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // A-Z rail hugs the right edge of the content
    {
        let grid = s.view == View::Library && s.mode == Mode::Grid;
        let area = l.az_area(s.view, grid);
        let h_px = (area.bottom - area.top) as f32;
        if h_px > 200.0 && x >= area.left as f32 - 3.0 && x <= area.right as f32
            && y >= area.top as f32 && y < area.bottom as f32 {
            let n = AZ_LETTERS.len();
            let i = (((y - area.top as f32) / (h_px / n as f32)) as usize).min(n - 1);
            if az_available(s, grid)[i] {
                h.letter = Some(i);
            }
            return true; // the rail swallows the click, greyed letters included
        }
    }
    false
}
/// 右下角的“定位当前歌曲”按钮。
pub(crate) fn hit_locate(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    if s.current.is_some() && matches!(s.view, View::Library | View::AllSongs | View::Recent)
        && rect_hit(&l.locate_btn(), x, y) {
        h.btn = 29;
    }
}
/// 内容区行：空库按钮、网格卡片、列表行。
pub(crate) fn hit_rows(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    if s.view == View::Library && s.order.is_empty() {
        // empty folder, or nothing scanned at all: one button, either surface
        if rect_hit(&l.empty_add_btn(), x, y) { h.btn = 20; }
    } else if s.view == View::Library && s.mode == Mode::Grid {
        // the painter clips at grid_y; the hit test has to as well, or a click in
        // the header lands on a card that is only half scrolled into view
        let scroll = s.scroll_grid.clamp(0.0, s.grid_max_scroll(l));
        let top = l.grid_y() - 6.0;
        let bottom = l.grid_y() + l.grid_view_h();
        if y >= top && y <= bottom {
            for (slot, &ai) in s.album_order.iter().enumerate() {
                let (cx, cy) = l.card_pos(slot, scroll);
                if x >= cx && x < cx + l.card_w && y >= cy && y < cy + l.card_h {
                    h.card = Some(ai);
                    break;
                }
            }
        }
    } else {
        let top = l.list_top(s.view);
        let max = (s.order.len() as f32 * l.row_h - l.list_view_h(s.view)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max);
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let i = ((y - top + scroll) / l.row_h).floor();
            if i >= 0.0 && (i as usize) < s.order.len() {
                h.row = Some(i as usize);
                let (_, _, _, right) = l.cols();
                if (x - (right - 52.0)).abs() < 15.0 {
                    h.heart = Some(i as usize);
                }
            }
        }
    }
}

