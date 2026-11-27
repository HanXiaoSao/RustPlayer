//! 应用状态与数据模型：曲库、视图、播放队列、搜索、排序、封面缓存。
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
use crate::render::cover::{Cover, CoverDone, CoverJob};
use crate::flac::Track;
use crate::layout::Layout;
use crate::edit_set_text;


// ---------------------------------------------------------------------------
// State + library model
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode { Grid, List }


#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortKey { Title, Artist, Album, Duration }


impl SortKey {
    pub(crate) fn label(self) -> &'static str {
        match self { SortKey::Title => "歌曲名", SortKey::Artist => "歌手",
                     SortKey::Album => "专辑", SortKey::Duration => "时长" }
    }
    pub(crate) fn all() -> [SortKey; 4] {
        [SortKey::Title, SortKey::Artist, SortKey::Album, SortKey::Duration]
    }
}


/// Sequential walks the visible list in order; Shuffle walks a queue that is
/// reshuffled only when the mode is switched on (never per click).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayMode {
    Sequential,
    Shuffle,
}


#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Library,
    Recent,
    AllSongs,
    Album(usize),
    Settings,
}


#[derive(Clone)]
pub(crate) struct Album {
    pub(crate) name: String,
    /// display artist: the only one, or 多位艺术家 when the tag disagrees
    pub(crate) artist: String,
    /// distinct artists seen on this album, in file order
    pub(crate) artists: Vec<String>,
    /// indices into State::tracks, in file order
    pub(crate) tracks: Vec<usize>,
}


pub(crate) struct State {
    pub(crate) tracks: Vec<Track>,
    pub(crate) albums: Vec<Album>,
    pub(crate) current: Option<usize>,
    pub(crate) view: View,
    /// track indices of the current view, rebuilt when the view changes
    pub(crate) order: Vec<usize>,
    pub(crate) recent: Vec<usize>,
    pub(crate) mode: Mode,
    pub(crate) sort: SortKey,
    pub(crate) menu_open: bool,
    pub(crate) hover_menu: Option<usize>,
    /// index of the folder row whose remove button is hovered
    pub(crate) hover_folder: Option<usize>,
    /// index of the sidebar folder whose row is hovered
    pub(crate) hover_nav_folder: Option<usize>,
    /// album indices in display order for the grid
    pub(crate) album_order: Vec<usize>,
    pub(crate) scroll_grid: f32,
    pub(crate) scroll_list: f32,
    pub(crate) hover_card: Option<usize>,
    pub(crate) hover_row: Option<usize>,
    /// 1..3 nav items, 4 = settings, 0 = none
    pub(crate) hover_nav: u8,
    /// 0 none, 1 play, 2 prev, 3 next, 4 play-all pill, 5 list toggle,
    /// 6 view mode, 7 sort, 8 theme, 9 immersive, 10..12 window buttons,
    /// 13 caption, 14 bar artwork, 17 like, 20 add-folder, 22 rescan,
    /// 25 transport mode switch, 26 search field
    pub(crate) hover_btn: u8,
    /// paths of liked tracks - hearts and persistence both read this
    pub(crate) liked: HashSet<String>,
    /// shuffled play order, built when shuffle is switched on
    pub(crate) shuffle: Vec<usize>,
    pub(crate) shuffle_pos: usize,
    pub(crate) play_mode: PlayMode,
    /// sidebar folder filter; None = the whole library
    pub(crate) folder_filter: Option<String>,
    /// text in the search box, and the query actually applied to the results
    pub(crate) search_input: String,
    pub(crate) search_query: String,
    /// hovered slot of the A-Z rail
    pub(crate) hover_letter: Option<usize>,
    /// row picked with a single click; double click plays it
    pub(crate) selected: Option<usize>,
    /// (track, timestamp) of the previous click, for manual double-click timing
    pub(crate) last_click: Option<(usize, u64)>,
    /// dragging the volume thumb: UI follows every move, the mixer is throttled
    pub(crate) vol_drag: bool,
    /// button under the pressed left button, for the "click registered" feedback
    pub(crate) pressed_btn: u8,
    pub(crate) pressed_row: Option<usize>,
    pub(crate) pressed_nav: u8,
    pub(crate) pressed_folder: Option<usize>,
    /// everything that has to survive a restart
    pub(crate) cfg: config::Config,
    pub(crate) covers: HashMap<usize, Cover>,
    pub(crate) pending: HashSet<usize>,
    pub(crate) failed: HashSet<usize>,
    pub(crate) want: Vec<usize>,
    pub(crate) cover_gen: u64,
    pub(crate) cover_seq: usize,
    /// immsersive now-playing page
    pub(crate) immersive: bool,
    /// damped lyric offset inside the immersive page
    pub(crate) lrc_y: f32,
    pub(crate) anim: bool,
    /// (timestamp in ms, line) of the current track; only the active line is used
    pub(crate) lrc: Vec<(u64, String)>,
    pub(crate) lrc_idx: i32,
}


/// Parent directory of a track path, as the folder views key on it.
pub(crate) fn dir_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|d| d.to_string_lossy().to_string())
        .unwrap_or_default()
}


/// Grouping key for an album name: case, surrounding spaces, full-width
/// punctuation and repeated blanks all collapse, so "Jay " / "jay" / "ＪＡＹ（Deluxe）"
/// style variants end up on one card instead of three.
pub(crate) fn norm_album(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.trim().chars() {
        let c = match c {
            '\u{3000}' => ' ',
            '（' => '(',
            '）' => ')',
            '【' => '[',
            '】' => ']',
            _ => c,
        };
        if c.is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        for lo in c.to_lowercase() {
            out.push(lo);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "未知专辑".to_string()
    } else {
        trimmed.to_string()
    }
}


pub(crate) fn rebuild_albums(s: &mut State) {
    s.albums.clear();
    let mut map: HashMap<String, usize> = HashMap::new();
    for i in 0..s.tracks.len() {
        let raw = s.tracks[i].album.trim().to_string();
        let key = norm_album(&s.tracks[i].album);
        let artist_raw = s.tracks[i].artist.trim().to_string();
        let artist = if artist_raw.is_empty() { "未知艺术家".to_string() } else { artist_raw };
        let ai = match map.get(&key) {
            Some(v) => *v,
            None => {
                // display the first spelling that actually appears in the tags
                let name = if raw.is_empty() { "未知专辑".to_string() } else { raw };
                s.albums.push(Album {
                    name,
                    artist: artist.clone(),
                    artists: Vec::new(),
                    tracks: Vec::new(),
                });
                let ai = s.albums.len() - 1;
                map.insert(key, ai);
                ai
            }
        };
        if !s.albums[ai].artists.iter().any(|x| x == &artist) {
            s.albums[ai].artists.push(artist);
        }
        s.albums[ai].tracks.push(i);
        s.tracks[i].album_idx = ai;
    }
    for a in s.albums.iter_mut() {
        a.artist = if a.artists.len() > 1 {
            "多位艺术家".to_string()
        } else {
            a.artists.first().cloned().unwrap_or_else(|| "未知艺术家".to_string())
        };
    }
    // album indices just moved: every cached cover belongs to the old numbering.
    // dispose_all frees the GDI+ bitmaps; clearing the map would leak them.
    s.dispose_all();
    s.failed.clear();
    s.want.clear();
    s.cover_gen += 1;
}


impl State {
    pub(crate) fn is_liked(&self, ti: usize) -> bool {
        match self.tracks.get(ti) {
            Some(t) => self.liked.contains(&t.path),
            None => false,
        }
    }

    pub(crate) fn is_current_liked(&self) -> bool {
        self.current.map(|i| self.is_liked(i)).unwrap_or(false)
    }

    /// Toggle the heart and write the config, so it is still there next start.
    pub(crate) fn toggle_like(&mut self, ti: usize) -> bool {
        let path = match self.tracks.get(ti) {
            Some(t) => t.path.clone(),
            None => return false,
        };
        let now = if self.liked.remove(&path) {
            false
        } else {
            self.liked.insert(path);
            true
        };
        self.cfg.liked = self.liked.iter().cloned().collect();
        self.cfg.liked.sort();
        self.cfg.save();
        now
    }

    /// Everything the user can currently see: search results win, otherwise the
    /// rows of the active view.
    pub(crate) fn visible_tracks(&self) -> Vec<usize> {
        if !self.search_query.trim().is_empty() {
            return self.search_results();
        }
        if self.view == View::Settings {
            return Vec::new();
        }
        if self.order.is_empty() {
            (0..self.tracks.len()).collect()
        } else {
            self.order.clone()
        }
    }

    /// True while the shuffled queue still describes the visible set.
    pub(crate) fn shuffle_matches(&self) -> bool {
        let list = self.visible_tracks();
        if list.len() != self.shuffle.len() {
            return false;
        }
        let set: HashSet<usize> = list.into_iter().collect();
        self.shuffle.iter().all(|t| set.contains(t))
    }

    /// What the transport walks: exactly the rows the user can see.
    pub(crate) fn queue_source(&self) -> Vec<usize> {
        self.visible_tracks()
    }

    /// Reshuffle the visible list. The current track is pulled to the front so
    /// flipping the mode on never jumps somewhere unrelated.
    pub(crate) fn rebuild_shuffle(&mut self) {
        let mut v = shuffled(self.queue_source());
        if v.len() > 1 {
            if let Some(cur) = self.current {
                if let Some(p) = v.iter().position(|&x| x == cur) {
                    v.swap(0, p);
                }
            }
        }
        self.shuffle = v;
        self.shuffle_pos = 0;
    }

    /// Play-all: build the queue for what is on screen and return its head.
    /// Unlike rebuild_shuffle this must NOT pull the current track forward -
    /// the whole point is to start from the top of a fresh order.
    pub(crate) fn play_all(&mut self) -> Option<usize> {
        let v = self.visible_tracks();
        if v.is_empty() {
            return None;
        }
        if self.play_mode == PlayMode::Shuffle {
            self.shuffle = shuffled(v);
            self.shuffle_pos = 0;
            self.shuffle.first().copied()
        } else {
            self.shuffle.clear();
            self.shuffle_pos = 0;
            v.first().copied()
        }
    }

    pub(crate) fn toggle_play_mode(&mut self) {
        self.play_mode = match self.play_mode {
            PlayMode::Shuffle => PlayMode::Sequential,
            PlayMode::Sequential => PlayMode::Shuffle,
        };
        if self.play_mode == PlayMode::Shuffle {
            self.rebuild_shuffle();
        } else {
            // back to list order: the queue would only confuse the sync
            self.shuffle.clear();
            self.shuffle_pos = 0;
        }
    }

    pub(crate) fn shuffle_step(&mut self, forward: bool) -> Option<usize> {
        if self.play_mode != PlayMode::Shuffle || self.shuffle.is_empty() {
            return None;
        }
        let n = self.shuffle.len();
        let pos = if forward {
            (self.shuffle_pos + 1) % n
        } else {
            (self.shuffle_pos + n - 1) % n
        };
        self.shuffle_pos = pos;
        Some(self.shuffle[pos])
    }

    /// Picking a row by hand moves the queue pointer, so the next "next" keeps
    /// walking from where the user jumped to.
    pub(crate) fn sync_shuffle_pos(&mut self, ti: usize) {
        if self.play_mode != PlayMode::Shuffle {
            return;
        }
        if let Some(pos) = self.shuffle.iter().position(|&x| x == ti) {
            self.shuffle_pos = pos;
        }
    }

    /// Every path that changes the query ends here, so the queue can never be
    /// left describing a list that is no longer on screen.
    pub(crate) fn apply_search(&mut self, q: String) {
        if q == self.search_query {
            return;
        }
        self.search_query = q;
        self.scroll_list = 0.0;
        if self.play_mode == PlayMode::Shuffle {
            self.rebuild_shuffle();
        }
    }

    /// Sidebar click: restrict the library (or every list) to one folder.
    pub(crate) fn clear_search(&mut self) {
        self.search_input.clear();
        self.apply_search(String::new());
        unsafe { edit_set_text(""); }
    }

    pub(crate) fn set_folder_filter(&mut self, dir: Option<String>) {
        self.folder_filter = dir;
        self.scroll_grid = 0.0;
        self.scroll_list = 0.0;
        // the queue belonged to the old set; the next shuffle rebuilds it
        self.shuffle.clear();
        self.shuffle_pos = 0;
        // refresh_order re-queues when the set actually changed; doing it twice
        // here would reshuffle on every switch
        self.refresh_order();
    }

    /// Header title: the filtered folder name, or the library.
    pub(crate) fn library_title(&self) -> String {
        match &self.folder_filter {
            Some(d) => Path::new(d)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| d.clone()),
            None => "我的音乐库".to_string(),
        }
    }

    /// Search always crosses folders - that is the point of it.
    pub(crate) fn search_results(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut v: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| {
                let t = &self.tracks[i];
                t.title.to_lowercase().contains(&q)
                    || t.artist.to_lowercase().contains(&q)
                    || t.album.to_lowercase().contains(&q)
            })
            .collect();
        let tr = &self.tracks;
        v.sort_by(|&a, &b| tr[a].title.to_lowercase().cmp(&tr[b].title.to_lowercase()));
        v
    }

    /// A-Z bucket of a track under the active sort key.
    pub(crate) fn letter_of(&self, ti: usize) -> char {
        let t = &self.tracks[ti];
        let key = match self.sort {
            SortKey::Artist => &t.artist,
            SortKey::Album => &t.album,
            _ => &t.title,
        };
        first_letter(key)
    }

    pub(crate) fn album_letter(&self, ai: usize) -> char {
        let a = &self.albums[ai];
        let key = if self.sort == SortKey::Artist { &a.artist } else { &a.name };
        first_letter(key)
    }

    /// Group the library by parent directory - straight from the in-memory
    /// track list, no second index to keep in sync.
    /// Returns (full dir, display name, track indices) sorted by folder name.
    pub(crate) fn folder_groups(&self) -> Vec<(String, String, Vec<usize>)> {
        let mut slot: HashMap<String, usize> = HashMap::new();
        let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            let dir = Path::new(&t.path)
                .parent()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            let g = match slot.get(&dir) {
                Some(&g) => g,
                None => {
                    let name = Path::new(&dir)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| dir.clone());
                    groups.push((dir.clone(), name, Vec::new()));
                    let g = groups.len() - 1;
                    slot.insert(dir, g);
                    g
                }
            };
            groups[g].2.push(i);
        }

        // songs inside a folder follow the active sort key
        let key = self.sort;
        let tr = &self.tracks;
        for g in groups.iter_mut() {
            g.2.sort_by(|&a, &b| {
                let (ta, tb) = (&tr[a], &tr[b]);
                let primary = match key {
                    SortKey::Title => ta.title.to_lowercase().cmp(&tb.title.to_lowercase()),
                    SortKey::Artist => ta.artist.to_lowercase().cmp(&tb.artist.to_lowercase()),
                    SortKey::Album => ta.album.to_lowercase().cmp(&tb.album.to_lowercase()),
                    SortKey::Duration => ta.duration.cmp(&tb.duration),
                };
                primary.then_with(|| ta.title.to_lowercase().cmp(&tb.title.to_lowercase()))
            });
        }
        groups.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        groups
    }

    pub(crate) fn album_of_current(&self) -> Option<usize> {
        self.current.and_then(|i| self.tracks.get(i)).map(|t| t.album_idx)
    }

    /// Rebuild the row order for the current view, applying the sort key.
    pub(crate) fn refresh_order(&mut self) {
        let mut v: Vec<usize> = match self.view {
            View::Library => match &self.folder_filter {
                Some(dir) => (0..self.tracks.len())
                    .filter(|&i| dir_of(&self.tracks[i].path) == *dir)
                    .collect(),
                None => (0..self.tracks.len()).collect(),
            },
            View::AllSongs => (0..self.tracks.len()).collect(),
            View::Recent => self.recent.clone(),
            View::Album(ai) => self.albums.get(ai).map(|a| a.tracks.clone()).unwrap_or_default(),
            View::Settings => Vec::new(),
        };
        let key = self.sort;
        let tr = &self.tracks;
        v.sort_by(|&a, &b| {
            let (ta, tb) = (&tr[a], &tr[b]);
            let primary = match key {
                SortKey::Title => ta.title.to_lowercase().cmp(&tb.title.to_lowercase()),
                SortKey::Artist => ta.artist.to_lowercase().cmp(&tb.artist.to_lowercase()),
                SortKey::Album => ta.album.to_lowercase().cmp(&tb.album.to_lowercase()),
                SortKey::Duration => ta.duration.cmp(&tb.duration),
            };
            primary.then_with(|| ta.title.to_lowercase().cmp(&tb.title.to_lowercase()))
        });
        self.order = v;
        self.hover_row = None;
        self.rebuild_album_order();
        // snapshot, not a reshuffle-per-play: only when the membership changed
        if self.play_mode == PlayMode::Shuffle && !self.shuffle_matches() {
            self.rebuild_shuffle();
        }
    }

    pub(crate) fn rebuild_album_order(&mut self) {
        let mut v: Vec<usize> = (0..self.albums.len()).collect();
        if let Some(dir) = &self.folder_filter {
            v.retain(|&ai| {
                self.albums[ai]
                    .tracks
                    .iter()
                    .any(|&ti| dir_of(&self.tracks[ti].path) == *dir)
            });
        }
        let key = self.sort;
        let (al, tr) = (&self.albums, &self.tracks);
        v.sort_by(|&a, &b| {
            let (aa, ab) = (&al[a], &al[b]);
            match key {
                SortKey::Artist => aa.artist.to_lowercase().cmp(&ab.artist.to_lowercase())
                    .then_with(|| aa.name.to_lowercase().cmp(&ab.name.to_lowercase())),
                SortKey::Duration => {
                    let da: u32 = aa.tracks.iter().map(|&t| tr[t].duration).sum();
                    let db: u32 = ab.tracks.iter().map(|&t| tr[t].duration).sum();
                    da.cmp(&db).then_with(|| aa.name.cmp(&ab.name))
                }
                // title / album both read naturally as album name
                _ => aa.name.to_lowercase().cmp(&ab.name.to_lowercase()),
            }
        });
        self.album_order = v;
    }

    pub(crate) fn set_sort(&mut self, k: SortKey) {
        if self.sort != k {
            self.sort = k;
            self.refresh_order();
        }
        self.menu_open = false;
    }

    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode != m {
            self.mode = m;
            // the two surfaces have their own offsets; one of them is now stale
            self.scroll_grid = 0.0;
            self.scroll_list = 0.0;
            self.cfg.view_mode = match m {
                Mode::Grid => "grid".to_string(),
                Mode::List => "list".to_string(),
            };
            self.cfg.save();
            self.refresh_order();
        }
    }

    /// The rows the table should show for the current view.
    pub(crate) fn table_rows(&self) -> &Vec<usize> {
        &self.order
    }

    pub(crate) fn set_view(&mut self, v: View) {
        if self.view != v {
            // the folder filter belongs to 本地音乐; the other lists are global.
            // Album pages keep it so going "back" returns to the same folder.
            if matches!(v, View::AllSongs | View::Recent) {
                self.folder_filter = None;
            }
            self.view = v;
            self.hover_card = None;
            self.refresh_order();
        }
    }

    /// Height of the grid *as drawn* - the filtered album order, not the whole
    /// library, or the wheel would scroll into empty space.
    pub(crate) fn grid_content_h(&self, l: &Layout) -> f32 {
        let n = self.album_order.len();
        if n == 0 { return 0.0; }
        let rows = (n + l.cols - 1) / l.cols;
        rows as f32 * l.card_h + (rows as f32 - 1.0) * l.gap_y
    }

    /// The one number paint / hit test / wheel all use.
    pub(crate) fn grid_max_scroll(&self, l: &Layout) -> f32 {
        (self.grid_content_h(l) - l.grid_view_h()).max(0.0)
    }

    /// Drain finished decodes, request missing cards, and drop everything that
    /// scrolled out of the viewport - the only place cover memory is created
    /// or released.
    pub(crate) fn sync_covers(&mut self, rx: &Receiver<CoverDone>, tx: &Sender<CoverJob>) {
        while let Ok(done) = rx.try_recv() {
            if done.gen != self.cover_gen { continue; }
            self.pending.remove(&done.album);
            if done.pix.is_empty() {
                // keep a record so a broken file is not re-decoded every frame
                self.failed.insert(done.album);
                continue;
            }
            if !self.want.contains(&done.album) { continue; }
            if let Some(c) = unsafe { Cover::new(done.pix, self.cover_seq) } {
                self.cover_seq += 1;
                self.covers.insert(done.album, c);
            }
        }
        for &ai in &self.want {
            if self.covers.contains_key(&ai) || self.pending.contains(&ai)
                || self.failed.contains(&ai) { continue; }
            let Some(ti) = self.albums.get(ai).and_then(|a| a.tracks.first()).copied() else { continue };
            let t = &self.tracks[ti];
            if t.cover_len == 0 || t.cover_len > 20_000_000 { continue; }
            self.pending.insert(ai);
            let _ = tx.send(CoverJob {
                album: ai, path: t.path.clone(), offset: t.cover_offset,
                len: t.cover_len, gen: self.cover_gen,
            });
        }
        let gone: Vec<usize> = self.covers.keys().copied()
            .filter(|k| !self.want.contains(k)).collect();
        for k in gone {
            if let Some(mut c) = self.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        self.pending.retain(|k| self.want.contains(k));
    }

    pub(crate) fn dispose_all(&mut self) {
        for (_, mut c) in self.covers.drain() { unsafe { c.dispose(); } }
        self.pending.clear();
    }
}


/// seed for the one shuffle per session; no rand crate in the tree
pub(crate) fn shuffle_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    ns ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}


/// Fisher-Yates over a copy; no rand crate in the tree.
pub(crate) fn shuffled(mut v: Vec<usize>) -> Vec<usize> {
    if v.len() > 1 {
        let mut seed = shuffle_seed() | 1;
        for i in (1..v.len()).rev() {
            seed = xorshift64(seed);
            let j = (seed % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
    v
}


pub(crate) fn xorshift64(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}


/// A-Z bucket for the index rail. Anything that does not start with a latin
/// letter lands in '#' so Chinese titles still have a home.
pub(crate) fn first_letter(s: &str) -> char {
    for c in s.chars() {
        if c.is_whitespace() {
            continue;
        }
        let u = c.to_ascii_uppercase();
        if u.is_ascii_alphabetic() {
            return u;
        }
        return '#';
    }
    '#'
}
