//! RustPlayer - Stage 4
//! Skeuomorphic visual layer: brushed-metal shell, inset playlist groove,
//! radial-lit metal buttons, glass progress bar and a framed cover.
//! Everything is drawn with GDI+ geometry / gradients / alpha - no bitmaps
//! loaded from disk. The only raster used is a 128x128 brushed-metal tile
//! generated procedurally in memory at startup (16 KB) and tiled as a brush.
//!
//! SPACE play/pause, LEFT/RIGHT prev/next, wheel scroll, click row to play,
//! drag & drop .flac files or a folder.

mod config;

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

// ---------------------------------------------------------------------------
// GDI+ flat API
// ---------------------------------------------------------------------------
#[repr(C)]
struct GpStartupInput {
    version: u32,
    debug_event_callback: *mut c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GpStartupInput, output: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(hdc: HDC, g: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipSetPixelOffsetMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;
    fn GdipCreatePath(mode: i32, path: *mut *mut c_void) -> i32;
    fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32,
                      start: f32, sweep: f32) -> i32;
    fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipClosePathFigure(path: *mut c_void) -> i32;
    fn GdipFillPath(g: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDeletePath(path: *mut c_void) -> i32;
    fn GdipDrawLine(g: *mut c_void, pen: *mut c_void,
                    x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipSetClipRect(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, combine: i32) -> i32;
    fn GdipSetClipPath(g: *mut c_void, path: *mut c_void, combine: i32) -> i32;
    fn GdipResetClip(g: *mut c_void) -> i32;
    // procedural texture
    fn GdipLoadImageFromStream(stream: *mut c_void, image: *mut *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipGetImageWidth(image: *mut c_void, width: *mut u32) -> i32;
    fn GdipGetImageHeight(image: *mut c_void, height: *mut u32) -> i32;
    fn GdipDrawImageRectRect(g: *mut c_void, image: *mut c_void,
                             dx: f32, dy: f32, dw: f32, dh: f32,
                             sx: f32, sy: f32, sw: f32, sh: f32,
                             src_unit: i32, attrs: *mut c_void,
                             callback: *mut c_void, data: *mut c_void) -> i32;
    // Stage 5: alpha text, clipping, flat background
    fn GdipAddPathEllipse(path: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipDrawPath(g: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32,
                                 scan0: *mut u8, bitmap: *mut *mut c_void) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn CreateStreamOnHGlobal(h: *mut c_void, delete_on_release: i32,
                             stream: *mut *mut c_void) -> i32;
}

// ARGB packer for GDI+ (alpha first).
fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

unsafe fn rounded_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let d = rr * 2.0;
    if d <= 0.0 {
        GdipAddPathLine(p, x, y, x + w, y);
        GdipAddPathLine(p, x + w, y, x + w, y + h);
        GdipAddPathLine(p, x + w, y + h, x, y + h);
    } else {
        GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    }
    GdipClosePathFigure(p);
    p
}

// ---------------------------------------------------------------------------
// Drawing primitives
// ---------------------------------------------------------------------------
unsafe fn fill_round(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) != 0 || b.is_null() { return; }
    let p = rounded_path(x, y, w, h, r);
    GdipFillPath(g, b, p);
    GdipDeletePath(p);
    GdipDeleteBrush(b);
}

// ---------------------------------------------------------------------------
// FLAC metadata: STREAMINFO + VORBIS_COMMENT + PICTURE location (no audio read)
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct Track {
    path: String,
    title: String,
    artist: String,
    album: String,
    duration: u32,
    cover_offset: u64,
    cover_len: u32,
    /// index into State::albums, filled in by rebuild_albums()
    album_idx: usize,
}

fn scan_flac(path: &str) -> Option<Track> {
    let mut f = File::open(path).ok()?;
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() || &sig != b"fLaC" { return None; }

    let (mut title, mut artist, mut album) = (String::new(), String::new(), String::new());
    let (mut rate, mut total) = (44100u32, 0u64);
    let (mut cover_offset, mut cover_len) = (0u64, 0u32);

    loop {
        let mut hdr = [0u8; 4];
        if f.read_exact(&mut hdr).is_err() { break; }
        let last = hdr[0] & 0x80 != 0;
        let typ = hdr[0] & 0x7f;
        let len = ((hdr[1] as usize) << 16) | ((hdr[2] as usize) << 8) | hdr[3] as usize;
        let block_start = f.stream_position().ok()?;

        match typ {
            0 => {
                let mut s = [0u8; 34];
                if f.read_exact(&mut s).is_err() { return None; }
                let v = u64::from_be_bytes([s[10], s[11], s[12], s[13], s[14], s[15], s[16], s[17]]);
                rate = (v >> 44) as u32;
                total = v & ((1u64 << 36) - 1);
                f.seek(SeekFrom::Start(block_start + len as u64)).ok()?;
            }
            4 => {
                let mut b = vec![0u8; len];
                if f.read_exact(&mut b).is_err() { return None; }
                if b.len() >= 8 {
                    let vendor = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                    let mut p = 4 + vendor;
                    if p + 4 <= b.len() {
                        let count = u32::from_le_bytes([b[p], b[p+1], b[p+2], b[p+3]]) as usize;
                        p += 4;
                        for _ in 0..count {
                            if p + 4 > b.len() { break; }
                            let n = u32::from_le_bytes([b[p], b[p+1], b[p+2], b[p+3]]) as usize;
                            p += 4;
                            if p + n > b.len() { break; }
                            let s = String::from_utf8_lossy(&b[p..p+n]);
                            if title.is_empty() {
                                if let Some(v) = s.strip_prefix("TITLE=") { title = v.to_string(); }
                            }
                            if artist.is_empty() {
                                if let Some(v) = s.strip_prefix("ARTIST=") { artist = v.to_string(); }
                            }
                            if album.is_empty() {
                                if let Some(v) = s.strip_prefix("ALBUM=") { album = v.to_string(); }
                            }
                            p += n;
                        }
                    }
                }
            }
            6 => {
                // PICTURE: type(4) mime_len(4) mime desc_len(4) desc
                //          width(4) height(4) depth(4) colors(4) data_len(4) data
                // The description is usually empty, but when it is not, every
                // offset after it shifts - that used to truncate the image data.
                let mut head = [0u8; 1024];
                let n = head.len().min(len);
                if f.read_exact(&mut head[..n]).is_err() { return None; }
                let mime_len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut p = 8 + mime_len;
                if p + 4 <= n {
                    let desc_len =
                        u32::from_be_bytes([head[p], head[p+1], head[p+2], head[p+3]]) as usize;
                    p += 4 + desc_len;
                }
                p += 16; // width, height, depth, colors
                if p + 4 <= n {
                    let img_len = u32::from_be_bytes([head[p], head[p+1], head[p+2], head[p+3]]) as u64;
                    if img_len > 0 && p as u64 + 4 + img_len <= len as u64 {
                        cover_offset = block_start + p as u64 + 4;
                        cover_len = img_len as u32;
                    }
                }
                f.seek(SeekFrom::Start(block_start + len as u64)).ok()?;
            }
            _ => { f.seek(SeekFrom::Current(len as i64)).ok()?; }
        }
        if last { break; }
    }

    let name = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
    Some(Track {
        path: path.to_string(),
        title: if title.is_empty() { name } else { title },
        artist,
        album,
        album_idx: 0,
        duration: if rate > 0 { (total / rate as u64) as u32 } else { 0 },
        cover_offset,
        cover_len,
    })
}

// ---------------------------------------------------------------------------
// Audio: bounded ring, generation-tagged so switches abort stale decodes
// ---------------------------------------------------------------------------
struct Ring { data: Vec<f32>, head: usize, len: usize }
impl Ring {
    fn new(cap: usize) -> Self { Self { data: vec![0.0; cap], head: 0, len: 0 } }
    fn push(&mut self, v: f32) {
        let i = (self.head + self.len) % self.data.len();
        self.data[i] = v;
        self.len += 1;
    }
    fn pop(&mut self) -> Option<f32> {
        if self.len == 0 { return None; }
        let v = self.data[self.head];
        self.head = (self.head + 1) % self.data.len();
        self.len -= 1;
        Some(v)
    }
    fn clear(&mut self) { self.head = 0; self.len = 0; }
}

struct Shared {
    ring: Mutex<Ring>,
    cv: Condvar,
    playing: AtomicBool,
    volume: AtomicU32,
    underruns: AtomicUsize,
    frames_out: AtomicUsize,
    track_start: AtomicUsize,
    gen: AtomicUsize,
}
impl Shared {
    fn push_all(&self, samples: &[f32], gen: usize) -> bool {
        let mut ring = self.ring.lock().unwrap();
        for &s in samples {
            while ring.len == ring.data.len() {
                if self.gen.load(Ordering::Relaxed) != gen { return false; }
                ring = self.cv.wait(ring).unwrap();
            }
            if self.gen.load(Ordering::Relaxed) != gen { return false; }
            ring.push(s);
        }
        self.cv.notify_all();
        true
    }
    fn set_volume(&self, v: f32) { self.volume.store(v.to_bits(), Ordering::Relaxed); }
    fn get_volume(&self) -> f32 { f32::from_bits(self.volume.load(Ordering::Relaxed)) }
}

fn decoder_thread(rx: Receiver<String>, shared: Arc<Shared>) {
    while let Ok(path) = rx.recv() {
        let gen = shared.gen.load(Ordering::Relaxed);
        shared.ring.lock().unwrap().clear();
        shared.cv.notify_all();

        let file = match File::open(&path) { Ok(f) => f, Err(_) => continue };
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("flac");
        let probed = match symphonia::default::get_probe().format(
            &hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
            Ok(p) => p, Err(_) => continue,
        };
        let mut format = probed.format;
        let track = match format.default_track() { Some(t) => t, None => continue };
        let tid = track.id;
        let params = track.codec_params.clone();
        let mut decoder = match symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default()) { Ok(d) => d, Err(_) => continue };

        loop {
            if shared.gen.load(Ordering::Relaxed) != gen { break; }
            let packet = match format.next_packet() { Ok(p) => p, Err(_) => break };
            if packet.track_id() != tid { continue; }
            let decoded = match decoder.decode(&packet) { Ok(d) => d, Err(_) => continue };
            let chans = decoded.spec().channels.count();
            let mut out = Vec::new();
            match decoded {
                AudioBufferRef::S32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i] as f32 / 2_147_483_648.0); }
                    }
                }
                AudioBufferRef::S16(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i] as f32 / 32_768.0); }
                    }
                }
                AudioBufferRef::F32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i]); }
                    }
                }
                _ => continue,
            }
            if !shared.push_all(&out, gen) { break; }
        }
    }
}

struct Audio { shared: Arc<Shared>, tx: Sender<String> }

fn start_audio() -> Audio {
    let shared = Arc::new(Shared {
        ring: Mutex::new(Ring::new(16_384)),
        cv: Condvar::new(),
        playing: AtomicBool::new(false),
        volume: AtomicU32::new(0.8f32.to_bits()),
        underruns: AtomicUsize::new(0),
        frames_out: AtomicUsize::new(0),
        track_start: AtomicUsize::new(0),
        gen: AtomicUsize::new(0),
    });

    let host = cpal::default_host();
    if let Some(device) = host.default_output_device() {
        let cfg = cpal::StreamConfig {
            channels: 2, sample_rate: 44_100, buffer_size: cpal::BufferSize::Default,
        };
        let cb = shared.clone();
        let callback = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let vol = cb.get_volume();
            let playing = cb.playing.load(Ordering::Relaxed);
            let mut ring = cb.ring.lock().unwrap();
            for s in data.iter_mut() {
                if playing {
                    if let Some(v) = ring.pop() {
                        *s = v * vol;
                        cb.frames_out.fetch_add(1, Ordering::Relaxed);
                    } else {
                        *s = 0.0;
                        cb.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                } else { *s = 0.0; }
            }
            if !data.is_empty() { cb.cv.notify_all(); }
        };
        let err_fn = |e| eprintln!("audio error: {e}");
        if let Ok(stream) = device.build_output_stream(cfg, callback, err_fn, None) {
            let _ = stream.play();
            Box::leak(Box::new(stream));
        }
    }

    let (tx, rx) = channel::<String>();
    let d = shared.clone();
    thread::spawn(move || decoder_thread(rx, d));
    Audio { shared, tx }
}

// ---------------------------------------------------------------------------
// State + library model
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Grid, List }

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey { Title, Artist, Album, Duration }

impl SortKey {
    fn label(self) -> &'static str {
        match self { SortKey::Title => "歌曲名", SortKey::Artist => "歌手",
                     SortKey::Album => "专辑", SortKey::Duration => "时长" }
    }
    fn all() -> [SortKey; 4] {
        [SortKey::Title, SortKey::Artist, SortKey::Album, SortKey::Duration]
    }
}

/// Sequential walks the visible list in order; Shuffle walks a queue that is
/// reshuffled only when the mode is switched on (never per click).
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayMode {
    Sequential,
    Shuffle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Recent,
    AllSongs,
    Album(usize),
    Settings,
}

#[derive(Clone)]
struct Album {
    name: String,
    /// display artist: the only one, or 多位艺术家 when the tag disagrees
    artist: String,
    /// distinct artists seen on this album, in file order
    artists: Vec<String>,
    /// indices into State::tracks, in file order
    tracks: Vec<usize>,
}

struct State {
    tracks: Vec<Track>,
    albums: Vec<Album>,
    current: Option<usize>,
    view: View,
    /// track indices of the current view, rebuilt when the view changes
    order: Vec<usize>,
    recent: Vec<usize>,
    mode: Mode,
    sort: SortKey,
    menu_open: bool,
    hover_menu: Option<usize>,
    /// index of the folder row whose remove button is hovered
    hover_folder: Option<usize>,
    /// index of the sidebar folder whose row is hovered
    hover_nav_folder: Option<usize>,
    /// album indices in display order for the grid
    album_order: Vec<usize>,
    scroll_grid: f32,
    scroll_list: f32,
    hover_card: Option<usize>,
    hover_row: Option<usize>,
    /// 1..3 nav items, 4 = settings, 0 = none
    hover_nav: u8,
    /// 0 none, 1 play, 2 prev, 3 next, 4 play-all pill, 5 list toggle,
    /// 6 view mode, 7 sort, 8 theme, 9 immersive, 10..12 window buttons,
    /// 13 caption, 14 bar artwork, 17 like, 20 add-folder, 22 rescan,
    /// 25 transport mode switch, 26 search field
    hover_btn: u8,
    /// paths of liked tracks - hearts and persistence both read this
    liked: HashSet<String>,
    /// shuffled play order, built when shuffle is switched on
    shuffle: Vec<usize>,
    shuffle_pos: usize,
    play_mode: PlayMode,
    /// sidebar folder filter; None = the whole library
    folder_filter: Option<String>,
    /// text in the search box, and the query actually applied to the results
    search_input: String,
    search_query: String,
    /// hovered slot of the A-Z rail
    hover_letter: Option<usize>,
    /// row picked with a single click; double click plays it
    selected: Option<usize>,
    /// (track, timestamp) of the previous click, for manual double-click timing
    last_click: Option<(usize, u64)>,
    /// dragging the volume thumb: UI follows every move, the mixer is throttled
    vol_drag: bool,
    /// button under the pressed left button, for the "click registered" feedback
    pressed_btn: u8,
    pressed_row: Option<usize>,
    pressed_nav: u8,
    pressed_folder: Option<usize>,
    /// everything that has to survive a restart
    cfg: config::Config,
    covers: HashMap<usize, Cover>,
    pending: HashSet<usize>,
    failed: HashSet<usize>,
    want: Vec<usize>,
    cover_gen: u64,
    cover_seq: usize,
    /// immsersive now-playing page
    immersive: bool,
    /// damped lyric offset inside the immersive page
    lrc_y: f32,
    anim: bool,
    /// (timestamp in ms, line) of the current track; only the active line is used
    lrc: Vec<(u64, String)>,
    lrc_idx: i32,
}

/// Parent directory of a track path, as the folder views key on it.
fn dir_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|d| d.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Grouping key for an album name: case, surrounding spaces, full-width
/// punctuation and repeated blanks all collapse, so "Jay " / "jay" / "ＪＡＹ（Deluxe）"
/// style variants end up on one card instead of three.
fn norm_album(name: &str) -> String {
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

fn rebuild_albums(s: &mut State) {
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
    fn is_liked(&self, ti: usize) -> bool {
        match self.tracks.get(ti) {
            Some(t) => self.liked.contains(&t.path),
            None => false,
        }
    }

    fn is_current_liked(&self) -> bool {
        self.current.map(|i| self.is_liked(i)).unwrap_or(false)
    }

    /// Toggle the heart and write the config, so it is still there next start.
    fn toggle_like(&mut self, ti: usize) -> bool {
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
    fn visible_tracks(&self) -> Vec<usize> {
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
    fn shuffle_matches(&self) -> bool {
        let list = self.visible_tracks();
        if list.len() != self.shuffle.len() {
            return false;
        }
        let set: HashSet<usize> = list.into_iter().collect();
        self.shuffle.iter().all(|t| set.contains(t))
    }

    /// What the transport walks: exactly the rows the user can see.
    fn queue_source(&self) -> Vec<usize> {
        self.visible_tracks()
    }

    /// Reshuffle the visible list. The current track is pulled to the front so
    /// flipping the mode on never jumps somewhere unrelated.
    fn rebuild_shuffle(&mut self) {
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
    fn play_all(&mut self) -> Option<usize> {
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

    fn toggle_play_mode(&mut self) {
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

    fn shuffle_step(&mut self, forward: bool) -> Option<usize> {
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
    fn sync_shuffle_pos(&mut self, ti: usize) {
        if self.play_mode != PlayMode::Shuffle {
            return;
        }
        if let Some(pos) = self.shuffle.iter().position(|&x| x == ti) {
            self.shuffle_pos = pos;
        }
    }

    /// Every path that changes the query ends here, so the queue can never be
    /// left describing a list that is no longer on screen.
    fn apply_search(&mut self, q: String) {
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
    fn clear_search(&mut self) {
        self.search_input.clear();
        self.apply_search(String::new());
        unsafe { edit_set_text(""); }
    }

    fn set_folder_filter(&mut self, dir: Option<String>) {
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
    fn library_title(&self) -> String {
        match &self.folder_filter {
            Some(d) => Path::new(d)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| d.clone()),
            None => "我的音乐库".to_string(),
        }
    }

    /// Search always crosses folders - that is the point of it.
    fn search_results(&self) -> Vec<usize> {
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
    fn letter_of(&self, ti: usize) -> char {
        let t = &self.tracks[ti];
        let key = match self.sort {
            SortKey::Artist => &t.artist,
            SortKey::Album => &t.album,
            _ => &t.title,
        };
        first_letter(key)
    }

    fn album_letter(&self, ai: usize) -> char {
        let a = &self.albums[ai];
        let key = if self.sort == SortKey::Artist { &a.artist } else { &a.name };
        first_letter(key)
    }

    /// Group the library by parent directory - straight from the in-memory
    /// track list, no second index to keep in sync.
    /// Returns (full dir, display name, track indices) sorted by folder name.
    fn folder_groups(&self) -> Vec<(String, String, Vec<usize>)> {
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

    fn album_of_current(&self) -> Option<usize> {
        self.current.and_then(|i| self.tracks.get(i)).map(|t| t.album_idx)
    }

    /// Rebuild the row order for the current view, applying the sort key.
    fn refresh_order(&mut self) {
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

    fn rebuild_album_order(&mut self) {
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

    fn set_sort(&mut self, k: SortKey) {
        if self.sort != k {
            self.sort = k;
            self.refresh_order();
        }
        self.menu_open = false;
    }

    fn set_mode(&mut self, m: Mode) {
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
    fn table_rows(&self) -> &Vec<usize> {
        &self.order
    }

    fn set_view(&mut self, v: View) {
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
    fn grid_content_h(&self, l: &Layout) -> f32 {
        let n = self.album_order.len();
        if n == 0 { return 0.0; }
        let rows = (n + l.cols - 1) / l.cols;
        rows as f32 * l.card_h + (rows as f32 - 1.0) * l.gap_y
    }

    /// The one number paint / hit test / wheel all use.
    fn grid_max_scroll(&self, l: &Layout) -> f32 {
        (self.grid_content_h(l) - l.grid_view_h()).max(0.0)
    }

    /// Drain finished decodes, request missing cards, and drop everything that
    /// scrolled out of the viewport - the only place cover memory is created
    /// or released.
    fn sync_covers(&mut self, rx: &Receiver<CoverDone>, tx: &Sender<CoverJob>) {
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

    fn dispose_all(&mut self) {
        for (_, mut c) in self.covers.drain() { unsafe { c.dispose(); } }
        self.pending.clear();
    }
}

// ---------------------------------------------------------------------------
// Layout - sidebar / content / floating bar, under a self-drawn title strip
// ---------------------------------------------------------------------------
const TITLE_H: f32 = 44.0;
#[derive(Clone, Copy)]
struct Layout {
    w: f32,
    h: f32,
    side_x: f32,
    side_y: f32,
    side_w: f32,
    side_h: f32,
    main_x: f32,
    main_y: f32,
    main_w: f32,
    main_h: f32,
    bar_x: f32,
    bar_y: f32,
    bar_w: f32,
    bar_h: f32,
    card_w: f32,
    card_h: f32,
    gap_x: f32,
    gap_y: f32,
    cols: usize,
    row_h: f32,
    head_h: f32,
}

impl Layout {
    fn new(w: f32, h: f32) -> Layout {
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
    fn wbtn(&self, i: usize) -> RECT {
        let w = 40.0;
        let x = self.w - 8.0 - (3.0 - i as f32) * w;
        // 44 px strip, 30 px button: 7 px of padding puts the centre on 22
        rect(x, 7.0, w, 30.0)
    }
    fn theme_btn(&self) -> RECT {
        rect(self.w - 8.0 - 3.0 * 40.0 - 40.0, 7.0, 34.0, 30.0)
    }
    fn immersive_btn(&self) -> RECT {
        let b = self.theme_btn();
        rect(b.left as f32 - 38.0, b.top as f32, 34.0, 30.0)
    }

    /// x of the first card column (the grid is centred in the content area)
    fn grid_x(&self) -> f32 {
        let total = self.cols as f32 * self.card_w + (self.cols as f32 - 1.0) * self.gap_x;
        self.main_x + ((self.main_w - total) * 0.5).max(4.0)
    }
    /// first baseline of the table header; the album page has a shorter header
    fn table_top(&self, view: View) -> f32 {
        match view {
            View::Album(_) => self.main_y + 104.0,
            _ => self.main_y + self.head_h - 8.0,
        }
    }
    /// first row of the table, below the column labels
    fn list_top(&self, view: View) -> f32 {
        self.table_top(view) + 38.0
    }
    fn list_view_h(&self, view: View) -> f32 {
        (self.main_h - (self.list_top(view) - self.main_y) - 4.0).max(60.0)
    }
    fn grid_y(&self) -> f32 {
        self.main_y + self.head_h
    }
    fn grid_view_h(&self) -> f32 {
        (self.main_h - self.head_h - 6.0).max(60.0)
    }
    fn card_pos(&self, idx: usize, scroll: f32) -> (f32, f32) {
        let row = idx / self.cols;
        let col = idx % self.cols;
        (
            self.grid_x() + col as f32 * (self.card_w + self.gap_x),
            self.grid_y() + row as f32 * (self.card_h + self.gap_y) - scroll,
        )
    }

    fn nav_rect(&self, i: usize) -> RECT {
        let y = self.side_y + 34.0 + i as f32 * 42.0;
        rect(self.side_x + 10.0, y, self.side_w - 20.0, 36.0)
    }

    fn play_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5, self.bar_y + 26.0)
    }
    fn prev_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5 - 48.0, self.bar_y + 26.0)
    }
    fn next_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5 + 48.0, self.bar_y + 26.0)
    }
    fn progress(&self) -> (f32, f32, f32, f32) {
        let cx = self.bar_x + self.bar_w * 0.5;
        (cx - 180.0, self.bar_y + 60.0, 360.0, 4.0)
    }
    fn volume(&self) -> (f32, f32, f32, f32) {
        let right = self.bar_x + self.bar_w - 46.0;
        (right - 84.0, self.bar_y + 40.0, 84.0, 3.0)
    }
    fn list_btn_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w - 26.0, self.bar_y + 42.0)
    }

    fn toggle_btn(&self) -> RECT {
        let b = self.sort_btn();
        rect(b.left as f32 - 38.0, b.top as f32, 30.0, 30.0)
    }
    fn sort_btn(&self) -> RECT {
        rect(self.main_x + self.main_w - 120.0, self.main_y + 10.0, 112.0, 30.0)
    }
    /// sidebar folder rows, under the 文件夹 label
    fn folder_nav_rect(&self, i: usize) -> RECT {
        rect(self.side_x + 10.0, self.side_y + 208.0 + i as f32 * 34.0,
             self.side_w - 20.0, 30.0)
    }

    /// sidebar entry, pinned above the library stats
    fn settings_rect(&self) -> RECT {
        rect(self.side_x + 10.0, self.side_y + self.side_h - 106.0, self.side_w - 20.0, 36.0)
    }
    fn settings_add_btn(&self) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 96.0, 168.0, 36.0)
    }
    fn settings_rescan_btn(&self) -> RECT {
        rect(self.main_x + 182.0, self.main_y + 96.0, 96.0, 36.0)
    }
    fn settings_row(&self, i: usize) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 176.0 + i as f32 * 52.0,
             (self.main_w - 8.0).min(620.0), 42.0)
    }
    fn settings_remove(&self, i: usize) -> RECT {
        let r = self.settings_row(i);
        rect(r.right as f32 - 34.0, r.top as f32 + 9.0, 24.0, 24.0)
    }
    /// the "add a folder" call to action inside the empty library state
    fn empty_add_btn(&self) -> RECT {
        let mid = self.main_y + self.head_h + (self.main_h - self.head_h) * 0.5;
        rect(self.main_x + self.main_w * 0.5 - 84.0, mid + 42.0, 168.0, 40.0)
    }

    /// A-Z rail: a narrow column hugging the right edge of the content
    fn az_area(&self, view: View, grid: bool) -> RECT {
        if grid {
            rect(self.main_x + self.main_w - 25.0, self.grid_y(), 18.0, self.grid_view_h())
        } else {
            rect(self.main_x + self.main_w - 25.0, self.list_top(view), 18.0,
                 self.list_view_h(view))
        }
    }
    fn az_slot(&self, area: RECT, i: usize, n: usize) -> RECT {
        let h = (area.bottom - area.top) as f32 / n as f32;
        rect(area.left as f32, area.top as f32 + i as f32 * h,
             (area.right - area.left) as f32, h)
    }

    /// search field, centred in the self-drawn title strip. Clamped so a narrow
    /// window cannot push it under the theme / immersive buttons.
    fn search_box(&self) -> RECT {
        let w = 300.0f32;
        let min_left = 168.0f32;
        let max_left = (self.w - 216.0 - w).max(min_left);
        let left = ((self.w - w) * 0.5).clamp(min_left, max_left);
        rect(left, 9.0, w, 26.0)
    }

    /// transport mode: a round icon pill and a separate label pill, both clickable
    fn play_mode_icon(&self) -> RECT {
        rect(self.main_x + 176.0, self.main_y + 35.0, 36.0, 27.0)
    }
    fn play_mode_label(&self) -> RECT {
        rect(self.main_x + 218.0, self.main_y + 35.0, 104.0, 27.0)
    }
    /// the whole 文件夹 caption row toggles the list, not just the arrow
    fn folders_header(&self) -> RECT {
        rect(self.side_x + 8.0, self.side_y + 178.0, self.side_w - 16.0, 26.0)
    }
    /// arrow inside the header, right aligned - drawing only
    fn folders_toggle(&self) -> RECT {
        let h = self.folders_header();
        rect(h.right as f32 - 22.0, h.top as f32 + 4.0, 14.0, 18.0)
    }
    /// floating "jump to the playing track" button
    fn locate_btn(&self) -> RECT {
        rect(self.main_x + self.main_w - 84.0, self.main_y + self.main_h - 104.0, 34.0, 34.0)
    }
    fn menu_rect(&self) -> RECT {
        let b = self.sort_btn();
        rect(b.left as f32 + 2.0, b.bottom as f32 + 6.0, 112.0, 4.0 * 34.0 + 10.0)
    }
    fn menu_item(&self, i: usize) -> RECT {
        let m = self.menu_rect();
        rect(m.left as f32 + 5.0, m.top as f32 + 5.0 + i as f32 * 34.0,
             (m.right - m.left) as f32 - 10.0, 34.0)
    }
    /// x of the title / artist / album columns and the right edge for duration
    fn cols(&self) -> (f32, f32, f32, f32) {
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

    fn title_panel(&self) -> RECT {
        rect(0.0, 0.0, self.w, TITLE_H)
    }
    fn side_panel(&self) -> RECT {
        rect(self.side_x - 6.0, self.side_y - 6.0, self.side_w + 12.0, self.side_h + 12.0)
    }
    fn main_panel(&self) -> RECT {
        rect(self.main_x - 6.0, self.main_y - 6.0, self.main_w + 12.0, self.main_h + 12.0)
    }
    fn bar_panel(&self) -> RECT {
        rect(self.bar_x - 26.0, self.bar_y - 24.0, self.bar_w + 52.0, self.bar_h + 44.0)
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> RECT {
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

fn rect_hit(r: &RECT, x: f32, y: f32) -> bool {
    x >= r.left as f32 && x < r.right as f32 && y >= r.top as f32 && y < r.bottom as f32
}

// ---------------------------------------------------------------------------
// Theme - every colour and alpha the UI uses lives here, so the light/dark
// switch is just one atomic read away.
// ---------------------------------------------------------------------------
struct Theme {
    page: (u8, u8, u8),
    side: (u8, u8, u8),
    bar: (u8, u8, u8),
    menu: (u8, u8, u8),
    text: (u8, u8, u8),
    text2: (u8, u8, u8),
    dim: (u8, u8, u8),
    mute: (u8, u8, u8),
    faint: (u8, u8, u8),
    accent: (u8, u8, u8),
    on_accent: (u8, u8, u8),
    /// translucent overlay colour: white on dark, black on light
    ink: (u8, u8, u8),
    /// scrim painted over the blurred artwork: black in dark mode so white text
    /// reads, white in light mode so the dark text does
    scrim_rgb: (u8, u8, u8),
    shadow_rgb: (u8, u8, u8),
    shadow_a: u8,
    hover_a: u8,
    sel_a: u8,
    chip_a: u8,
    cover_ph: u8,
    scrim: u8,
}

static DARK_T: Theme = Theme {
    page: (0x10, 0x10, 0x12),
    side: (0x17, 0x17, 0x1B),
    bar: (0x1C, 0x1C, 0x21),
    menu: (0x25, 0x25, 0x2C),
    text: (0xF2, 0xF2, 0xF5),
    text2: (0xD6, 0xD6, 0xDC),
    dim: (0x9A, 0x9A, 0xA4),
    mute: (0x5E, 0x5E, 0x68),
    faint: (0x45, 0x45, 0x4E),
    accent: (0xFF, 0xB8, 0x6B),
    on_accent: (0x1A, 0x14, 0x0C),
    ink: (255, 255, 255),
    scrim_rgb: (0, 0, 0),
    shadow_rgb: (0, 0, 0),
    shadow_a: 26,
    hover_a: 9,
    sel_a: 18,
    chip_a: 12,
    cover_ph: 14,
    scrim: 122,
};

static LIGHT_T: Theme = Theme {
    page: (0xF5, 0xF3, 0xF0),
    side: (0xFC, 0xFB, 0xF9),
    bar: (0xFF, 0xFF, 0xFF),
    menu: (0xFF, 0xFF, 0xFF),
    text: (0x1D, 0x1C, 0x1B),
    text2: (0x3A, 0x38, 0x36),
    dim: (0x6E, 0x6A, 0x66),
    mute: (0x8B, 0x85, 0x7D),
    faint: (0xA5, 0x9F, 0x96),
    accent: (0xE0, 0x7A, 0x3C),
    on_accent: (0xFF, 0xFF, 0xFF),
    ink: (0, 0, 0),
    scrim_rgb: (255, 255, 255),
    shadow_rgb: (0, 0, 0),
    shadow_a: 18,
    hover_a: 7,
    sel_a: 11,
    chip_a: 8,
    cover_ph: 9,
    scrim: 182,
};

static DARK_MODE: AtomicBool = AtomicBool::new(true);

fn th() -> &'static Theme {
    if DARK_MODE.load(Ordering::Relaxed) { &DARK_T } else { &LIGHT_T }
}
/// GDI text carries no alpha, so "faded" has to mean blended into the page.
fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}
fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}
fn set_dark(v: bool) {
    DARK_MODE.store(v, Ordering::Relaxed);
}

/// GDI COLORREF (0x00BBGGRR).
fn rgb(c: (u8, u8, u8)) -> u32 {
    ((c.2 as u32) << 16) | ((c.1 as u32) << 8) | c.0 as u32
}
/// GDI+ ARGB.
fn ga(a: u8, c: (u8, u8, u8)) -> u32 {
    argb(a, c.0, c.1, c.2)
}

// short accessors used all over the painters
fn c_page() -> u32 { rgb(th().page) }
fn c_text() -> u32 { rgb(th().text) }
fn c_text2() -> u32 { rgb(th().text2) }
fn c_dim() -> u32 { rgb(th().dim) }
fn c_mute() -> u32 { rgb(th().mute) }
fn c_faint() -> u32 { rgb(th().faint) }
fn c_accent() -> u32 { rgb(th().accent) }
fn g_text() -> u32 { ga(255, th().text) }
fn g_dim() -> u32 { ga(255, th().dim) }
fn g_mute() -> u32 { ga(255, th().mute) }
fn g_accent() -> u32 { ga(255, th().accent) }
fn g_text_a(a: u8) -> u32 { ga(a, th().text) }
fn g_side() -> u32 { ga(255, th().side) }
fn g_bar() -> u32 { ga(255, th().bar) }
/// translucent ink overlay (hover / pressed / dividers)
fn hov(a: u8) -> u32 { argb(a, th().ink.0, th().ink.1, th().ink.2) }
fn shadow_col() -> u32 { argb(th().shadow_a, th().shadow_rgb.0, th().shadow_rgb.1, th().shadow_rgb.2) }

// ---------------------------------------------------------------------------
// Text (GDI: one cached font per size/weight, ClearType off the DIB)
// ---------------------------------------------------------------------------
thread_local! {
    static FONTS: RefCell<HashMap<(i32, i32), usize>> = RefCell::new(HashMap::new());
}

unsafe fn font_for(size: i32, weight: i32) -> usize {
    FONTS.with(|m| {
        let mut m = m.borrow_mut();
        *m.entry((size, weight)).or_insert_with(|| {
            let face: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
            CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr()) as usize
        })
    })
}

unsafe fn text(hdc: HDC, s: &str, x: i32, y: i32, color: u32, size: i32, weight: i32) {
    let font = font_for(size, weight);
    if font == 0 { return; }
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    SetBkMode(hdc, 1);
    let wide: Vec<u16> = s.encode_utf16().collect();
    TextOutW(hdc, x, y, wide.as_ptr(), wide.len() as i32);
    SelectObject(hdc, old);
}

unsafe fn text_w(hdc: HDC, s: &str, size: i32, weight: i32) -> i32 {
    let font = font_for(size, weight);
    if font == 0 { return 0; }
    let old = SelectObject(hdc, font as *mut c_void);
    let wide: Vec<u16> = s.encode_utf16().collect();
    let mut sz: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
    SelectObject(hdc, old);
    sz.cx
}

unsafe fn text_right(hdc: HDC, s: &str, x_right: i32, y: i32, color: u32, size: i32, weight: i32) {
    let w = text_w(hdc, s, size, weight);
    text(hdc, s, x_right - w, y, color, size, weight);
}

unsafe fn ellipsize(hdc: HDC, s: &str, size: i32, weight: i32, max_w: i32) -> String {
    if text_w(hdc, s, size, weight) <= max_w { return s.to_string(); }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        if text_w(hdc, &cand, size, weight) <= max_w { lo = mid } else { hi = mid - 1 }
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Front buffer
// ---------------------------------------------------------------------------
struct BackBuffer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}
impl Default for BackBuffer {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0 }
    }
}
impl BackBuffer {
    unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }
    /// `true` means the surface was recreated and everything must be repainted.
    unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32) -> bool {
        if !self.dc.is_null() && self.w == w && self.h == h { return false; }
        self.release();
        if w <= 0 || h <= 0 { return false; }
        let dc = CreateCompatibleDC(ref_dc);
        if dc.is_null() { return false; }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = ptr::null_mut();
        let bmp = CreateDIBSection(ref_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { DeleteDC(dc); return false; }
        ptr::write_bytes(bits as *mut u8, 0xFF, (w as usize) * (h as usize) * 4);
        let old = SelectObject(dc, bmp as HGDIOBJ);
        *self = Self { dc, bmp, old, w, h };
        true
    }
}

// ---------------------------------------------------------------------------
// Cover cache: decoded on a worker thread, rounded + masked there, disposed the
// moment a card leaves the viewport.
// ---------------------------------------------------------------------------
const COVER_PX: i32 = 160;
const COVER_RADIUS: f32 = 12.0;

struct CoverJob {
    album: usize,
    path: String,
    offset: u64,
    len: u32,
    gen: u64,
}
struct CoverDone {
    album: usize,
    gen: u64,
    pix: Vec<u8>,
}

struct Cover {
    img: *mut c_void,
    /// GdipCreateBitmapFromScan0 borrows this buffer: it must outlive `img`
    _pix: Vec<u8>,
    id: usize,
}
impl Cover {
    unsafe fn new(pix: Vec<u8>, id: usize) -> Option<Cover> {
        let mut img: *mut c_void = ptr::null_mut();
        let hr = GdipCreateBitmapFromScan0(COVER_PX, COVER_PX, COVER_PX * 4, 0x0026_200A,
            pix.as_ptr() as *mut u8, &mut img);
        if hr != 0 || img.is_null() { return None; }
        Some(Cover { img, _pix: pix, id })
    }
    unsafe fn dispose(&mut self) {
        if !self.img.is_null() {
            GdipDisposeImage(self.img);
            self.img = ptr::null_mut();
        }
    }
}

/// Decode a FLAC picture block straight to a 160x160 RGBA tile. Runs off the UI
/// thread: a 1500px JPEG costs 10-30 ms, which would be visible while scrolling.
unsafe fn decode_cover(path: &str, offset: u64, len: u32) -> Option<Vec<u8>> {
    if len == 0 || len > 20_000_000 { return None; }
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; len as usize];
    if f.read_exact(&mut bytes).is_err() { return None; }

    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if hmem.is_null() { return None; }
    let dst = GlobalLock(hmem) as *mut u8;
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    GlobalUnlock(hmem);
    let mut stream: *mut c_void = ptr::null_mut();
    if CreateStreamOnHGlobal(hmem, 1, &mut stream) != 0 { return None; }
    let mut img: *mut c_void = ptr::null_mut();
    if GdipLoadImageFromStream(stream, &mut img) != 0 || img.is_null() {
        (*(stream as *mut IUnknown)).Release();
        return None;
    }

    let mut iw = 0u32;
    let mut ih = 0u32;
    GdipGetImageWidth(img, &mut iw);
    GdipGetImageHeight(img, &mut ih);
    if iw == 0 || ih == 0 {
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }

    // draw into a scratch 32bpp surface, then copy the pixels out
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
    bmi.bmiHeader.biWidth = COVER_PX;
    bmi.bmiHeader.biHeight = -COVER_PX;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut c_void = ptr::null_mut();
    let bmp = CreateDIBSection(ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits,
        ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }
    ptr::write_bytes(bits as *mut u8, 0, (COVER_PX * COVER_PX * 4) as usize);

    let dc = CreateCompatibleDC(ptr::null_mut());
    if dc.is_null() {
        DeleteObject(bmp as HGDIOBJ);
        GdipDisposeImage(img);
        (*(stream as *mut IUnknown)).Release();
        return None;
    }
    let old = SelectObject(dc, bmp as HGDIOBJ);
    let mut g: *mut c_void = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, 2);
        GdipSetInterpolationMode(g, 7);
        let side = iw.min(ih) as f32;
        let sx = (iw as f32 - side) * 0.5;
        let sy = (ih as f32 - side) * 0.5;
        GdipDrawImageRectRect(g, img, 0.0, 0.0, COVER_PX as f32, COVER_PX as f32,
            sx, sy, side, side, 2, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        GdipDeleteGraphics(g);
    }
    SelectObject(dc, old);
    DeleteDC(dc);

    // GDI+ does not reliably write alpha into a DIB, so the rounded mask is
    // applied by hand: 1px analytic coverage of the rounded square.
    let mut out = vec![0u8; (COVER_PX * COVER_PX * 4) as usize];
    ptr::copy_nonoverlapping(bits as *const u8, out.as_mut_ptr(), out.len());
    let n = COVER_PX as f32;
    for y in 0..COVER_PX {
        let py = y as f32 + 0.5;
        for x in 0..COVER_PX {
            let px = x as f32 + 0.5;
            let d = sd_round_box(px, py, n * 0.5, n * 0.5, n * 0.5, n * 0.5, COVER_RADIUS);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let i = ((y * COVER_PX + x) * 4) as usize;
            out[i + 3] = (cov * 255.0 + 0.5) as u8;
        }
    }

    DeleteObject(bmp as HGDIOBJ);
    GdipDisposeImage(img);
    (*(stream as *mut IUnknown)).Release();
    Some(out)
}

/// signed distance to an axis-aligned rounded box
fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn cover_worker(rx: Receiver<CoverJob>, tx: Sender<CoverDone>) {
    while let Ok(job) = rx.recv() {
        let pix = unsafe { decode_cover(&job.path, job.offset, job.len) }.unwrap_or_default();
        // GDI+ decodes the full-size artwork to build a 160px tile; the heap it
        // grabs for a 1400px JPEG stays committed unless it is compacted.
        unsafe {
            let heap = GetProcessHeap();
            if !heap.is_null() { HeapCompact(heap, 0); }
        }
        if tx.send(CoverDone { album: job.album, gen: job.gen, pix }).is_err() { break; }
    }
}

// ---------------------------------------------------------------------------
// LRC: kept from the previous stage - only the active line is shown now, under
// the track info in the bottom bar.
// ---------------------------------------------------------------------------
fn parse_stamp(tag: &str) -> Option<u64> {
    let (m, rest) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let (s, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => match rest.split_once(':') {
            Some((s, f)) => (s, Some(f)),
            None => (rest, None),
        },
    };
    let s: u64 = s.trim().parse().ok()?;
    let frac_ms = match frac {
        None => 0,
        Some(f) => {
            let digits: String = f.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() { 0 } else {
                let take = digits.len().min(3);
                let v: u64 = digits[..take].parse().ok()?;
                match take { 1 => v * 100, 2 => v * 10, _ => v }
            }
        }
    };
    Some(m * 60_000 + s * 1000 + frac_ms)
}

fn parse_lrc(text: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut offset: i64 = 0;
    let mut offset_seen = false;
    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() { continue; }
        let mut rest = line;
        let mut stamps: Vec<u64> = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = &stripped[end + 1..];
            if let Some(ms) = parse_stamp(tag) {
                stamps.push(ms);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
                offset_seen = true;
            }
        }
        let body = rest.trim();
        if body.is_empty() || stamps.is_empty() { continue; }
        for ms in stamps {
            out.push((ms, body.to_string()));
        }
    }
    out.sort_by_key(|l| l.0);
    if offset_seen && offset != 0 {
        for l in out.iter_mut() {
            l.0 = (l.0 as i64 + offset).max(0) as u64;
        }
    }
    out
}

fn load_lrc(path: &str) -> Vec<(u64, String)> {
    let p = Path::new(path);
    let (Some(stem), Some(dir)) = (p.file_stem().and_then(|s| s.to_str()), p.parent()) else {
        return Vec::new();
    };
    let direct = dir.join(format!("{}.lrc", stem));
    if let Ok(bytes) = std::fs::read(&direct) {
        return parse_lrc(&String::from_utf8_lossy(&bytes));
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let f = e.path();
            let is_lrc = f.extension().and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("lrc")).unwrap_or(false);
            if !is_lrc { continue; }
            if f.file_stem().and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case(stem)).unwrap_or(false) {
                if let Ok(bytes) = std::fs::read(&f) {
                    return parse_lrc(&String::from_utf8_lossy(&bytes));
                }
            }
        }
    }
    Vec::new()
}

fn lyric_index(lines: &[(u64, String)], ms: u64) -> i32 {
    let mut idx = -1i32;
    for (i, (t, _)) in lines.iter().enumerate() {
        if *t <= ms { idx = i as i32 } else { break; }
    }
    idx
}

// ---------------------------------------------------------------------------
// Primitives
// ---------------------------------------------------------------------------
/// Card / bar shadow: a couple of translucent rounded rects, never a hard edge.
unsafe fn soft_shadow(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32,
                      spread: f32, alpha: u8, layers: usize) {
    let per = (alpha as f32 / layers as f32).round().max(1.0) as u8;
    for i in 0..layers {
        let t = (i as f32 + 1.0) / layers as f32;
        let grow = spread * t;
        let dy = spread * 0.5 * t;
        fill_round(g, x - grow, y - grow + dy, w + grow * 2.0, h + grow * 2.0,
                   r + grow, argb(per, 0, 0, 0));
    }
}

/// Cover art with rounded corners: GDI+ has no rounded blit, so clip to a path.
unsafe fn draw_cover(g: *mut c_void, img: *mut c_void, x: f32, y: f32, size: f32, radius: f32) {
    let p = rounded_path(x, y, size, size, radius);
    if p.is_null() {
        return;
    }
    GdipSetClipPath(g, p, 1);
    GdipDrawImageRectRect(g, img, x, y, size, size, 0.0, 0.0,
        COVER_PX as f32, COVER_PX as f32, 2,
        ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    GdipResetClip(g);
    GdipDeletePath(p);
}

unsafe fn glyph_play(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (hw, hh) = (s * 0.42, s * 0.48);
    GdipAddPathLine(p, cx - hw * 0.55, cy - hh, cx + hw, cy);
    GdipAddPathLine(p, cx + hw, cy, cx - hw * 0.55, cy + hh);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}

unsafe fn glyph_pause(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let bw = s * 0.16;
    let bh = s * 0.46;
    fill_round(g, cx - s * 0.26, cy - bh, bw, bh * 2.0, 2.0, color);
    fill_round(g, cx + s * 0.10, cy - bh, bw, bh * 2.0, 2.0, color);
}

unsafe fn glyph_skip(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (hw, hh) = (s * 0.26, s * 0.30);
    let bx = cx - dir * s * 0.10;
    GdipAddPathLine(p, bx - dir * hw, cy - hh, bx + dir * hw, cy);
    GdipAddPathLine(p, bx + dir * hw, cy, bx - dir * hw, cy + hh);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
    fill_round(g, cx + dir * s * 0.24, cy - hh, 2.0, hh * 2.0, 1.0, color);
}

/// gear: one ring plus eight teeth, reads fine at 15 px
unsafe fn glyph_gear(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r * 0.62, cy - r * 0.62, r * 1.24, r * 1.24);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::PI / 4.0;
        GdipDrawLine(g, pen, cx + a.cos() * (r * 0.78), cy + a.sin() * (r * 0.78),
                     cx + a.cos() * r, cy + a.sin() * r);
    }
    GdipDeletePen(pen);
}

/// two crossing arrows: the shuffle mark
unsafe fn glyph_shuffle(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let (l, r, h) = (cx - s, cx + s, s * 0.55);
    GdipDrawLine(g, pen, l, cy + h, cx + s * 0.3, cy - h);
    GdipDrawLine(g, pen, cx + s * 0.3, cy - h, r - 2.5, cy - h);
    GdipDrawLine(g, pen, r - 4.0, cy - h - 2.4, r, cy - h);
    GdipDrawLine(g, pen, r - 4.0, cy - h + 2.4, r, cy - h);
    GdipDrawLine(g, pen, l, cy - h, cx + s * 0.3, cy + h);
    GdipDrawLine(g, pen, cx + s * 0.3, cy + h, r - 2.5, cy + h);
    GdipDrawLine(g, pen, r - 4.0, cy + h - 2.4, r, cy + h);
    GdipDrawLine(g, pen, r - 4.0, cy + h + 2.4, r, cy + h);
    GdipDeletePen(pen);
}

/// three stacked lines with a small play mark: "play in order"
unsafe fn glyph_sequence(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    for i in 0..3 {
        let y = cy - s * 0.55 + i as f32 * s * 0.55;
        fill_round(g, cx - s * 0.2, y - 0.9, s * 1.2, 1.8, 0.9, color);
    }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s, cy - s * 0.62, cx - s * 0.35, cy - s * 0.62);
    GdipAddPathLine(p, cx - s * 0.35, cy - s * 0.62, cx - s * 0.35, cy + s * 0.62);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() {
        GdipFillPath(g, b, p);
        GdipDeleteBrush(b);
    }
    GdipDeletePath(p);
}

unsafe fn glyph_search(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.5, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx + r * 0.7, cy + r * 0.7, cx + r * 1.55, cy + r * 1.55);
    GdipDeletePen(pen);
}

unsafe fn glyph_chevron(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.8, 2, &mut pen) != 0 || pen.is_null() { return; }
    GdipDrawLine(g, pen, cx + dir * s * 0.3, cy - s * 0.45, cx - dir * s * 0.25, cy);
    GdipDrawLine(g, pen, cx - dir * s * 0.25, cy, cx + dir * s * 0.3, cy + s * 0.45);
    GdipDeletePen(pen);
}

unsafe fn glyph_disc(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    fill_round(g, cx - r * 0.24, cy - r * 0.24, r * 0.48, r * 0.48, r * 0.24, color);
    GdipDeletePen(pen);
}

unsafe fn glyph_clock(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, 1.4, 2, &mut pen) != 0 || pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx, cy - r * 0.5, cx, cy);
    GdipDrawLine(g, pen, cx, cy, cx + r * 0.45, cy + r * 0.28);
    GdipDeletePen(pen);
}

unsafe fn glyph_list(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    for i in 0..3 {
        let y = cy - s * 0.5 + i as f32 * s * 0.5;
        fill_round(g, cx - s * 0.55, y - 1.0, s * 1.1, 2.0, 1.0, color);
    }
}

unsafe fn glyph_speaker(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s * 0.5, cy - s * 0.22, cx - s * 0.2, cy - s * 0.22);
    GdipAddPathLine(p, cx - s * 0.2, cy - s * 0.22, cx + s * 0.15, cy - s * 0.52);
    GdipAddPathLine(p, cx + s * 0.15, cy - s * 0.52, cx + s * 0.15, cy + s * 0.52);
    GdipAddPathLine(p, cx + s * 0.15, cy + s * 0.52, cx - s * 0.2, cy + s * 0.22);
    GdipAddPathLine(p, cx - s * 0.2, cy + s * 0.22, cx - s * 0.5, cy + s * 0.22);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}



unsafe fn glyph_heart(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // two lobes + a triangle: readable at 13 px, no font glyph needed
    fill_round(g, cx - s * 0.85, cy - s * 0.55, s * 0.9, s * 0.9, s * 0.45, color);
    fill_round(g, cx - s * 0.05, cy - s * 0.55, s * 0.9, s * 0.9, s * 0.45, color);
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s * 0.83, cy + s * 0.05, cx + s * 0.83, cy + s * 0.05);
    GdipAddPathLine(p, cx + s * 0.83, cy + s * 0.05, cx, cy + s * 0.9);
    GdipClosePathFigure(p);
    let mut b: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut b) == 0 && !b.is_null() { GdipFillPath(g, b, p); }
    if !b.is_null() { GdipDeleteBrush(b); }
    GdipDeletePath(p);
}


unsafe fn ellipse_path(x: f32, y: f32, w: f32, h: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathEllipse(p, x, y, w, h);
    GdipClosePathFigure(p);
    p
}

// ---------------------------------------------------------------------------
// Immersive background: the cover at 1/4 resolution, box-blurred three times
// and stretched over the window. A 1600px artwork would cost 4 MB at full size;
// at 1/4 it is 0.26 MB and, being blurred, indistinguishable.
// ---------------------------------------------------------------------------
struct ImmBg {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    key: usize,
}
impl Default for ImmBg {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0, key: 0 }
    }
}

fn box_blur(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: i32, horizontal: bool) {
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
    unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }

    unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32, cover: Option<&Cover>) {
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

    unsafe fn paint(&self, dst: HDC, w: i32, h: i32) {
        if self.dc.is_null() { return; }
        SetStretchBltMode(dst, COLORONCOLOR);
        StretchBlt(dst, 0, 0, w, h, self.dc, 0, 0, self.w, self.h, SRCCOPY);
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------
unsafe fn draw_titlebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let cy = TITLE_H * 0.5;
    glyph_disc(g, 26.0, cy, 6.5, g_accent());
    // 12 px text sits ~6 px above its baseline box: keeps the optical centre at cy
    text(hdc, "RustPlayer", 40, (cy - 6.0) as i32, c_text(), 12, 600);

    // search field - the strip is the only chrome we own, so it doubles as the
    // command bar. Only the backdrop is drawn here: the text, caret and IME live
    // in the native EDIT child that sits on top.
    if !s.immersive {
        let sb = l.search_box();
        let (sx, sy) = (sb.left as f32, sb.top as f32);
        let (sw, sh) = ((sb.right - sb.left) as f32, (sb.bottom - sb.top) as f32);
        let editing = unsafe { EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND };
        let shot = s.hover_btn == 26;
        let spress = s.pressed_btn == 26;
        // the fill must stay identical to the EDIT brush or a seam shows where
        // the control sits inside the capsule, so hover is a ring instead
        fill_round(g, sx, sy, sw, sh, 8.0, ga(255, search_bg()));
        if shot && !editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(hov(if spress { 60 } else { 34 }), 1.0, 2, &mut pen) == 0
                && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 7.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        if editing {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(g_accent(), 1.0, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(sx + 0.5, sy + 0.5, sw - 1.0, sh - 1.0, 7.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        glyph_search(g, sx + 16.0, sy + sh * 0.5, 5.0,
                     if editing || shot { g_text() } else { g_mute() });
    }

    // expand / collapse into the immersive player
    let ib = l.immersive_btn();
    if s.hover_btn == 9 || s.pressed_btn == 9 {
        fill_round(g, ib.left as f32, ib.top as f32, (ib.right - ib.left) as f32,
                   (ib.bottom - ib.top) as f32, 6.0,
                   hov(if s.pressed_btn == 9 { 26 } else { 14 }));
    }
    let icx = (ib.left + ib.right) as f32 * 0.5;
    let icy = (ib.top + ib.bottom) as f32 * 0.5;
    let icol = if s.immersive { g_accent() } else { g_dim() };
    if s.immersive {
        // collapse: chevron down inside a tray
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(icol, 1.5, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, icx - 4.5, icy - 3.0, icx, icy + 2.5);
            GdipDrawLine(g, pen, icx, icy + 2.5, icx + 4.5, icy - 3.0);
            GdipDrawLine(g, pen, icx - 6.0, icy + 5.5, icx + 6.0, icy + 5.5);
            GdipDeletePen(pen);
        }
    } else {
        // expand: four corner brackets
        for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let x = icx + dx * 5.0;
            let y = icy + dy * 5.0;
            fill_round(g, if dx < 0.0 { x } else { x - 5.0 }, y - 1.0, 5.0, 2.0, 1.0, icol);
            fill_round(g, x - 1.0, if dy < 0.0 { y } else { y - 5.0 }, 2.0, 5.0, 1.0, icol);
        }
    }

    // theme toggle: sun when dark, moon when light
    let tb = l.theme_btn();
    if s.hover_btn == 8 || s.pressed_btn == 8 {
        fill_round(g, tb.left as f32, tb.top as f32, (tb.right - tb.left) as f32,
                   (tb.bottom - tb.top) as f32, 6.0,
                   hov(if s.pressed_btn == 8 { 26 } else { 14 }));
    }
    let tcx = (tb.left + tb.right) as f32 * 0.5;
    let tcy = (tb.top + tb.bottom) as f32 * 0.5;
    let col = if s.hover_btn == 8 { g_text() } else { g_dim() };
    if is_dark() {
        // sun: ring + rays
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(col, 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            let p = ellipse_path(tcx - 3.6, tcy - 3.6, 7.2, 7.2);
            GdipDrawPath(g, pen, p);
            GdipDeletePath(p);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                GdipDrawLine(g, pen, tcx + a.cos() * 6.2, tcy + a.sin() * 6.2,
                             tcx + a.cos() * 8.0, tcy + a.sin() * 8.0);
            }
            GdipDeletePen(pen);
        }
    } else {
        // moon: disc with a bite taken out
        let p = ellipse_path(tcx - 5.6, tcy - 5.6, 11.2, 11.2);
        fill_round(g, tcx - 5.6, tcy - 5.6, 11.2, 11.2, 5.6, col);
        GdipDeletePath(p);
        fill_round(g, tcx - 2.0, tcy - 8.0, 10.0, 10.0, 5.0, ga(255, th().page));
    }

    // minimise / maximise / close
    for i in 0..3 {
        let b = l.wbtn(i);
        let id = 10 + i as u8;
        let hot = s.hover_btn == id;
        let press = s.pressed_btn == id;
        let (bx, by) = (b.left as f32, b.top as f32);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let close = i == 2;
        if hot || press {
            fill_round(g, bx, by, bw, bh, 6.0,
                       if close { if press { argb(255, 0xA3, 0x22, 0x16) }
                                  else { argb(255, 0xC4, 0x2B, 0x1C) } }
                       else { hov(if press { 30 } else { 16 }) });
        }
        let gc = if hot && close { ga(255, (255, 255, 255)) }
                 else if hot { g_text() } else { g_dim() };
        let cx = bx + bw * 0.5;
        let cyy = by + bh * 0.5;
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(gc, 1.3, 2, &mut pen) != 0 || pen.is_null() { continue; }
        match i {
            0 => { GdipDrawLine(g, pen, cx - 5.0, cyy, cx + 5.0, cyy); }
            1 => {
                if IsZoomed(l_hwnd()) != 0 {
                    GdipDrawLine(g, pen, cx - 4.0, cyy - 4.0, cx + 2.0, cyy - 4.0);
                    GdipDrawLine(g, pen, cx + 2.0, cyy - 4.0, cx + 2.0, cyy + 2.0);
                    GdipDrawLine(g, pen, cx - 2.0, cyy - 2.0, cx + 4.0, cyy - 2.0);
                    GdipDrawLine(g, pen, cx - 2.0, cyy - 2.0, cx - 2.0, cyy + 4.0);
                    GdipDrawLine(g, pen, cx - 4.0, cyy + 4.0, cx + 2.0, cyy + 4.0);
                } else {
                    let p = rounded_path(cx - 5.0, cyy - 5.0, 10.0, 10.0, 2.0);
                    GdipDrawPath(g, pen, p);
                    GdipDeletePath(p);
                }
            }
            _ => {
                GdipDrawLine(g, pen, cx - 5.0, cyy - 5.0, cx + 5.0, cyy + 5.0);
                GdipDrawLine(g, pen, cx + 5.0, cyy - 5.0, cx - 5.0, cyy + 5.0);
            }
        }
        GdipDeletePen(pen);
    }
}

unsafe fn draw_sidebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

/// Two segments, two jobs: the round icon only switches the mode, the label is
/// the play-all action for whatever is on screen right now.
unsafe fn draw_play_mode(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

unsafe fn draw_library_header(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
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

unsafe fn draw_menu(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

unsafe fn draw_main(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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
unsafe fn draw_empty_library(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

unsafe fn draw_grid(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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
unsafe fn draw_table(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, top: f32) {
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

unsafe fn draw_track_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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
unsafe fn draw_scrollbar(g: *mut c_void, l: &Layout, top: f32, view_h: f32,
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
unsafe fn draw_locate(g: *mut c_void, s: &State, l: &Layout) {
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
fn locate_current(s: &mut State, l: &Layout) {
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

const AZ_LETTERS: [&str; 27] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
    "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "#",
];

fn az_index(c: char) -> usize {
    if c == '#' {
        26
    } else {
        (c as u8).wrapping_sub(b'A') as usize
    }
}

/// Which letters actually exist in what is on screen right now.
fn az_available(s: &State, grid: bool) -> [bool; 27] {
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

unsafe fn draw_az_rail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, view: View, grid: bool) {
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
fn az_jump(s: &mut State, l: &Layout, view: View, grid: bool, idx: usize) {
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
unsafe fn draw_search(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

unsafe fn draw_settings(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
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

unsafe fn draw_bar_chrome(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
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
unsafe fn draw_bar_live(g: *mut c_void, hdc: HDC, s: &State, a: &Audio, l: &Layout) {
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
// Immersive now-playing page
// ---------------------------------------------------------------------------
const LYR_SLOT: f32 = 46.0;

unsafe fn draw_immersive(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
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

// ---------------------------------------------------------------------------
// Bar cache: everything except the progress row is static per (track, state)
// ---------------------------------------------------------------------------
struct Chrome {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    key: (i32, i32, i32, u8, u8, usize, u8, u8),
}
impl Default for Chrome {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(),
               w: 0, h: 0, key: (0, 0, 0, 0, 0, 0, 0, 0) }
    }
}
impl Chrome {
    unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }

    unsafe fn ensure(&mut self, ref_dc: HDC, l: &Layout, s: &State, a: &Audio) {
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

/// Solid fill straight through GDI: no brush lifetime to manage.
unsafe fn fill_rect_gdi(dc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    if brush.is_null() { return; }
    let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    FillRect(dc, &mut r, brush);
    DeleteObject(brush as HGDIOBJ);
}

// ---------------------------------------------------------------------------
// Frame composition
// ---------------------------------------------------------------------------
unsafe fn paint_all(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                    l: &Layout, chrome: &mut Chrome, imm: &mut ImmBg) {
    GdipSetSmoothingMode(g, 2);
    GdipSetPixelOffsetMode(g, 2);
    fill_rect_gdi(bb, 0, 0, l.w as i32, l.h as i32, c_page());
    if s.immersive {
        draw_immersive(g, hdc, bb, s, a, l, imm);
        draw_titlebar(g, hdc, s, l);
        return;
    }
    draw_titlebar(g, hdc, s, l);
    draw_sidebar(g, hdc, s, l);
    draw_main(g, hdc, s, l);
    chrome.ensure(bb, l, s, a);
    let p = l.bar_panel();
    if !chrome.dc.is_null() {
        BitBlt(bb, p.left, p.top, p.right - p.left, p.bottom - p.top, chrome.dc, 0, 0, SRCCOPY);
    }
    draw_bar_live(g, hdc, s, a, l);
    draw_menu(g, hdc, s, l);
}

unsafe fn paint_panels(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                       l: &Layout, chrome: &mut Chrome, imm: &mut ImmBg, dirty: &RECT) -> RECT {
    GdipSetSmoothingMode(g, 2);
    GdipSetPixelOffsetMode(g, 2);

    let mut acc = RECT { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };
    let touched = |r: RECT, acc: &mut RECT| {
        if r.right <= dirty.left || r.left >= dirty.right
            || r.bottom <= dirty.top || r.top >= dirty.bottom {
            return false;
        }
        acc.left = acc.left.min(r.left);
        acc.top = acc.top.min(r.top);
        acc.right = acc.right.max(r.right);
        acc.bottom = acc.bottom.max(r.bottom);
        true
    };

    if s.immersive {
        // the immersive page owns the whole window; repaint it as one piece
        fill_rect_gdi(bb, 0, 0, l.w as i32, l.h as i32, c_page());
        draw_immersive(g, hdc, bb, s, a, l, imm);
        draw_titlebar(g, hdc, s, l);
        acc.left = 0; acc.top = 0; acc.right = l.w as i32; acc.bottom = l.h as i32;
        return acc;
    }

    let tp = l.title_panel();
    if touched(tp, &mut acc) {
        fill_rect_gdi(bb, 0, 0, l.w as i32, TITLE_H as i32, c_page());
        draw_titlebar(g, hdc, s, l);
    }
    let side = l.side_panel();
    if touched(side, &mut acc) {
        fill_rect_gdi(bb, side.left, side.top, side.right - side.left, side.bottom - side.top, c_page());
        draw_sidebar(g, hdc, s, l);
    }
    let main = l.main_panel();
    if touched(main, &mut acc) {
        fill_rect_gdi(bb, main.left, main.top, main.right - main.left, main.bottom - main.top, c_page());
        draw_main(g, hdc, s, l);
    }
    let bar = l.bar_panel();
    if touched(bar, &mut acc) {
        chrome.ensure(bb, l, s, a);
        if !chrome.dc.is_null() {
            BitBlt(bb, bar.left, bar.top, bar.right - bar.left, bar.bottom - bar.top,
                   chrome.dc, 0, 0, SRCCOPY);
        }
        draw_bar_live(g, hdc, s, a, l);
    }
    acc
}

fn client_size(h: HWND) -> (u32, u32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut r) };
    ((r.right-r.left).max(0) as u32, (r.bottom-r.top).max(0) as u32)
}

// ---------------------------------------------------------------------------
// Frameless window plumbing
//
// The caption is stripped from the style but WS_THICKFRAME stays on, so DWM
// still draws the drop shadow and the resize frame. WM_NCCALCSIZE then tells
// Windows the client covers the whole window (minus the inflated frame when
// maximised, which is the bit that otherwise clips 8 px off every edge).
// ---------------------------------------------------------------------------
static mut VOL_LAST_MS: u64 = 0;
static mut OLD_FRAME_PROC: usize = 0;
static mut MAIN_HWND: usize = 0;
static mut CANVAS_HWND: usize = 0;
/// search debounce: the timer only flips this flag, the paint applies the query
static SEARCH_FIRE: AtomicBool = AtomicBool::new(false);
const SEARCH_TIMER: usize = 11;

/// The search field is a real Win32 EDIT child: it owns the caret, the selection,
/// the clipboard and the IME, which is the only way typing reliably works for a
/// window that paints itself. The canvas only draws the capsule underneath.
static mut EDIT_HWND: usize = 0;
static mut OLD_EDIT_PROC: usize = 0;
static mut EDIT_BRUSH: usize = 0;
static mut EDIT_BRUSH_COLOR: u32 = 0;
/// text pushed by EN_CHANGE; consumed by the paint, which owns the app state
static mut EDIT_PENDING: Option<String> = None;
static mut EDIT_SHOWN: bool = true;
/// the pointer left the window / the app lost activation: hover has to be dropped
static HOVER_LEAVE: AtomicBool = AtomicBool::new(false);
/// true while the pointer sits on the search EDIT, whose moves the canvas never sees
static mut EDIT_HOVER: bool = false;

const EM_SETCUEBANNER: u32 = 0x1501;
const EN_CHANGE_CODE: u32 = 0x0300;
fn l_hwnd() -> HWND { unsafe { MAIN_HWND as HWND } }
static mut OLD_CANVAS_PROC: usize = 0;

const RESIZE_BAND: i32 = 6;

/// The capsule and the EDIT must share one fill colour or a seam shows where the
/// control sits inside the drawn box.
fn search_bg() -> (u8, u8, u8) {
    blend(th().page, th().ink, 0.05)
}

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

unsafe fn edit_place(l: &Layout) {
    let e = EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    let b = l.search_box();
    // HWND_TOP: the canvas covers the whole client and paints itself, so a child
    // created after it ends up *below* it and the typed text stays invisible.
    SetWindowPos(e, HWND_TOP, b.left + 28, b.top + 3,
                 (b.right - b.left) - 38, (b.bottom - b.top) - 6,
                 SWP_NOACTIVATE);
}

unsafe fn edit_set_text(t: &str) {
    let e = EDIT_HWND as HWND;
    if e.is_null() {
        return;
    }
    let w = wide(t);
    SetWindowTextW(e, w.as_ptr());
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
        }
    }
    if msg == WM_MOUSELEAVE {
        EDIT_HOVER = false;
        return 0;
    }
    if msg == WM_KEYDOWN {
        match w as i32 {
            0x1B => {
                let empty = wide("");
                SetWindowTextW(hwnd, empty.as_ptr());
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
                EDIT_PENDING = Some(edit_text());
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

/// Depth-first walk over a music folder. DirEntry::file_type does not follow
/// reparse points, so a junction pointing back up the tree cannot loop us; the
/// depth cap is the second belt for very deep libraries.
fn collect_flac(dir: &Path, out: &mut Vec<String>, depth: u32) {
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

fn add_paths(state: &Rc<RefCell<State>>, paths: &[String]) -> usize {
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
struct BrowseInfoW {
    hwnd_owner: HWND,
    pidl_root: *mut c_void,
    psz_display_name: *mut u16,
    lpsz_title: *const u16,
    ul_flags: u32,
    lpfn: *mut c_void,
    l_param: isize,
    i_image: i32,
}

const BIF_RETURNONLYFSDIRS: u32 = 0x0000_0001;
const BIF_EDITBOX: u32 = 0x0000_0010;

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

unsafe fn pick_folder(owner: HWND) -> Option<String> {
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
fn add_folder(state: &Rc<RefCell<State>>, owner: HWND, canvas: HWND) {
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

fn rescan_library(state: &Rc<RefCell<State>>, canvas: HWND) {
    let folders = state.borrow().cfg.folders.clone();
    if folders.is_empty() {
        return;
    }
    add_paths(state, &folders);
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}

/// Drop the whole index and rebuild it from the configured folders. Album
/// indices are the key of the cover cache, so everything has to go together.
fn reload_library(state: &Rc<RefCell<State>>, audio: &Audio, canvas: HWND) {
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

fn play_at(state: &Rc<RefCell<State>>, audio: &Audio, idx: usize) {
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

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// seed for the one shuffle per session; no rand crate in the tree
fn shuffle_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    ns ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Fisher-Yates over a copy; no rand crate in the tree.
fn shuffled(mut v: Vec<usize>) -> Vec<usize> {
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

fn xorshift64(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

/// next / previous track: the shuffled queue when shuffle is on, otherwise the
/// visible rows in order - never the whole library behind a folder filter.
fn step_track(s: &mut State, forward: bool) -> Option<usize> {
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

/// A-Z bucket for the index rail. Anything that does not start with a latin
/// letter lands in '#' so Chinese titles still have a home.
fn first_letter(s: &str) -> char {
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

unsafe fn window_box(h: HWND) -> Option<config::WindowBox> {
    let mut r: RECT = std::mem::zeroed();
    if GetWindowRect(h, &mut r) == 0 {
        return None;
    }
    Some(config::WindowBox { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

fn want_set(s: &State, l: &Layout) -> Vec<usize> {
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

struct Hit {
    nav: u8,
    card: Option<usize>,
    row: Option<usize>,
    /// row index whose heart was clicked
    heart: Option<usize>,
    /// settings row whose remove button was clicked
    folder: Option<usize>,
    /// sidebar folder row that was clicked
    nav_folder: Option<usize>,
    /// A-Z rail slot under the cursor
    letter: Option<usize>,
    btn: u8,
    menu: Option<usize>,
}


fn hit_test(s: &State, l: &Layout, x: f32, y: f32) -> Hit {
    let mut h = Hit { nav: 0, card: None, row: None, heart: None, folder: None,
                     nav_folder: None, letter: None, btn: 0, menu: None };

    // self-drawn title strip: window buttons, or the drag handle
    if y < TITLE_H {
        if rect_hit(&l.theme_btn(), x, y) { h.btn = 8; }
        else if rect_hit(&l.immersive_btn(), x, y) { h.btn = 9; }
        else {
            for i in 0..3 {
                if rect_hit(&l.wbtn(i), x, y) { h.btn = 10 + i as u8; }
            }
        }
        if h.btn == 0 && !s.immersive && rect_hit(&l.search_box(), x, y) {
            h.btn = 26; // focus the search field, do not drag the window
        }
        if h.btn == 0 { h.btn = 13; } // caption: drag the window
        return h;
    }
    if s.immersive { return h; }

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
    let dist = |cx: f32, cy: f32| ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
    let (pcx, pcy) = l.play_c();
    let (vcx, vcy) = l.prev_c();
    let (ncx, ncy) = l.next_c();
    let (lx, ly) = l.list_btn_c();
    if dist(pcx, pcy) < 22.0 { h.btn = 1; }
    else if dist(vcx, vcy) < 18.0 { h.btn = 2; }
    else if dist(ncx, ncy) < 18.0 { h.btn = 3; }
    else if dist(lx, ly) < 16.0 { h.btn = 5; }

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
        return h;
    }

    // the transport pills are drawn on every content header, results included
    if !s.visible_tracks().is_empty()
        && (!s.search_query.trim().is_empty()
            || matches!(s.view, View::Library | View::AllSongs | View::Recent)) {
        if rect_hit(&l.play_mode_icon(), x, y) {
            h.btn = 25;
            return h;
        }
        if rect_hit(&l.play_mode_label(), x, y) {
            h.btn = 27;
            return h;
        }
    }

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
        return h;
    }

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
        return h;
    }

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
            return h; // the rail swallows the click, greyed letters included
        }
    }

    if s.current.is_some() && matches!(s.view, View::Library | View::AllSongs | View::Recent)
        && rect_hit(&l.locate_btn(), x, y) {
        h.btn = 29;
    }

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
    h
}

fn main() {
    let input = GpStartupInput { version: 1, debug_event_callback: ptr::null_mut(),
        suppress_background_thread: 0, suppress_external_codecs: 0 };
    let mut token = 0usize;
    assert_eq!(unsafe { GdiplusStartup(&mut token, &input, ptr::null_mut()) }, 0);

    // settings first: theme and volume have to be right before the first paint
    let cfg = config::Config::load();
    set_dark(cfg.dark);
    let start_box = cfg.window;
    let start_max = cfg.maximized;

    let audio = Arc::new(start_audio());
    audio.shared.set_volume(cfg.volume);

    // cover decoding lives on its own thread: a 1500px JPEG is 10-30 ms and the
    // grid would stutter while scrolling if that ran on the UI thread
    let (job_tx, job_rx) = channel::<CoverJob>();
    let (done_tx, done_rx) = channel::<CoverDone>();
    thread::spawn(move || cover_worker(job_rx, done_tx));

    let state = Rc::new(RefCell::new(State {
        tracks: Vec::new(), albums: Vec::new(), current: None,
        view: View::Library, order: Vec::new(), recent: Vec::new(),
        mode: if cfg.view_mode == "grid" { Mode::Grid } else { Mode::List },
        sort: SortKey::Title, menu_open: false, hover_menu: None,
        hover_folder: None, hover_nav_folder: None,
        album_order: Vec::new(),
        scroll_grid: 0.0, scroll_list: 0.0,
        hover_card: None, hover_row: None, hover_nav: 0, hover_btn: 0,
        liked: cfg.liked.iter().cloned().collect(),
        shuffle: Vec::new(), shuffle_pos: 0, play_mode: PlayMode::Sequential,
        folder_filter: None,
        search_input: String::new(), search_query: String::new(),
        hover_letter: None, selected: None, last_click: None,
        vol_drag: false, pressed_btn: 0, pressed_row: None,
        pressed_nav: 0, pressed_folder: None,
        cfg,
        covers: HashMap::new(), pending: HashSet::new(), failed: HashSet::new(),
        want: Vec::new(),
        cover_gen: 1, cover_seq: 1, lrc: Vec::new(), lrc_idx: -1,
        immersive: false, lrc_y: 0.0, anim: false,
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
    let (w, h) = client_size(wh);
    unsafe {
        SetWindowPos(ch, ptr::null_mut(), 0, 0, w as i32, h as i32,
            SWP_NOZORDER | SWP_NOACTIVATE);
        create_search_edit(wh);
        edit_place(&Layout::new(w as f32, h as f32));
    }

    let pending = Arc::new(AtomicUsize::new(0));
    let anim = Arc::new(AtomicBool::new(false));
    // Ticker: the bar only needs 5 Hz, and covers only need a nudge while some
    // are still decoding. Nothing wakes up when paused with a full grid.
    {
        let sh = audio.shared.clone();
        let win = wh as usize;
        let cv = ch as usize;
        let pend = pending.clone();
        let anim_t = anim.clone();
        thread::spawn(move || {
            let mut last_sec = usize::MAX;
            let mut beat = 0u32;
            loop {
                let busy = anim_t.load(Ordering::Relaxed);
                thread::sleep(std::time::Duration::from_millis(if busy { 16 } else { 40 }));
                if busy {
                    if unsafe { IsIconic(win as HWND) } == 0 {
                        unsafe { InvalidateRect(cv as HWND, ptr::null(), 0); }
                    }
                    continue;
                }
                let waiting = pend.load(Ordering::Relaxed) > 0;
                let playing = sh.playing.load(Ordering::Relaxed);
                if !waiting && !playing { continue; }
                if unsafe { IsIconic(win as HWND) } != 0 { continue; }
                let (cw, chh) = client_size(win as HWND);
                let l = Layout::new(cw as f32, chh as f32);
                if waiting {
                    let r = l.main_panel();
                    unsafe { InvalidateRect(cv as HWND, &r, 0); }
                }
                if !playing { continue; }
                beat += 1;
                let done = sh.frames_out.load(Ordering::Relaxed)
                    .saturating_sub(sh.track_start.load(Ordering::Relaxed));
                let sec = done / 88_200;
                if sec != last_sec || beat % 5 == 0 {
                    last_sec = sec;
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
            add_paths(&state, &all);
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
    if !paths.is_empty() && !state.borrow().tracks.is_empty() {
        let n = state.borrow().tracks.len();
        play_at(&state, &audio, start_index.min(n - 1));
    }

    let canvas_handle = canvas.handle.clone();
    let window_handle = window.handle.clone();
    let cb_state = state.clone();
    let cb_audio = audio.clone();
    let back = Rc::new(RefCell::new(BackBuffer::default()));
    let cb_back = back.clone();
    let chrome = Rc::new(RefCell::new(Chrome::default()));
    let cb_chrome = chrome.clone();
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
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                    }
                    if let Some(t) = EDIT_PENDING.take() {
                        if t != s.search_input {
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
                        let done = cb_audio.shared.frames_out.load(Ordering::Relaxed)
                            .saturating_sub(cb_audio.shared.track_start.load(Ordering::Relaxed));
                        let ms = (done as u64) * 1000 / 44_100;
                        s.lrc_idx = lyric_index(&s.lrc, ms);
                    }

                    // what this frame wants on screen, then sync the cache
                    s.want = want_set(&s, &l);
                    s.sync_covers(&cb_done, &cb_jobs);
                    cb_pending.store(s.pending.len(), Ordering::Relaxed);

                    cb_anim.store(s.anim, Ordering::Relaxed);
                    let mut chm = cb_chrome.borrow_mut();
                    let mut imm = cb_imm.borrow_mut();
                    let d = &ps.rcPaint;
                    let full = recreated || stale || s.menu_open
                        || (d.left <= 0 && d.top <= 0
                            && d.right >= cw as i32 && d.bottom >= chh as i32);
                    if full {
                        paint_all(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut chm, &mut imm);
                        BitBlt(ps.hdc, 0, 0, cw as i32, chh as i32, bb.dc, 0, 0, SRCCOPY);
                    } else {
                        let r = paint_panels(g, bb.dc, bb.dc, &mut s, &cb_audio, &l, &mut chm, &mut imm, d);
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
                let searching = !s.search_query.is_empty();
                if searching {
                    let n = s.search_results().len();
                    let max = (n as f32 * l.row_h - l.list_view_h(View::Library)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, max);
                } else if s.view == View::Settings {
                    // nothing to scroll on the settings page
                } else if s.view == View::Library {
                    // The library can show either surface; advance both offsets so
                    // whichever one is on screen follows the wheel. The idle one
                    // costs nothing and is clamped to its own content anyway.
                    let gmax = s.grid_max_scroll(&l);
                    s.scroll_grid = (s.scroll_grid - step * 90.0).clamp(0.0, gmax);
                    let lmax = (s.order.len() as f32 * l.row_h
                        - l.list_view_h(View::Library)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, lmax);
                } else {
                    let content = s.order.len() as f32 * l.row_h;
                    let max = (content - l.list_view_h(s.view)).max(0.0);
                    s.scroll_list = (s.scroll_list - step * 64.0).clamp(0.0, max);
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
                    if s.vol_drag {
                        let (vx, _, vw, _) = l.volume();
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        s.cfg.volume = v;
                        drop(s);
                        let now = now_ms();
                        let due = unsafe { now.saturating_sub(VOL_LAST_MS) >= 30 };
                        if due {
                            unsafe { VOL_LAST_MS = now; }
                            cb_audio.shared.set_volume(v);
                        }
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                        return;
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let menu_hover = if s.menu_open { h.menu } else { None };
                let changed = s.hover_nav != h.nav || s.hover_btn != h.btn
                    || s.hover_card != h.card || s.hover_row != h.row
                    || s.hover_menu != menu_hover || s.hover_folder != h.folder
                    || s.hover_nav_folder != h.nav_folder || s.hover_letter != h.letter;
                s.hover_nav = h.nav;
                s.hover_btn = h.btn;
                s.hover_card = h.card;
                s.hover_row = h.row;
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
                {
                    // volume strip: grab the thumb and follow the pointer
                    let (vx, vy, vw, vh) = l.volume();
                    let (x, y) = (pt.x as f32, pt.y as f32);
                    if x >= vx - 20.0 && x <= vx + vw + 10.0
                        && y >= vy - 12.0 && y <= vy + vh + 12.0 {
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        {
                            let mut s = cb_state.borrow_mut();
                            s.vol_drag = true;
                            s.cfg.volume = v;
                        }
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            SetCapture(ch);
                            VOL_LAST_MS = now_ms();
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                let (drag, pressed) = {
                    let mut s = cb_state.borrow_mut();
                    let h = hit_test(&s, &l, pt.x as f32, pt.y as f32);
                    if h.btn == 13 {
                        (true, 0u8)
                    } else {
                        s.pressed_btn = h.btn;
                        s.pressed_row = h.row;
                        s.pressed_nav = h.nav;
                        s.pressed_folder = h.folder;
                        (false, h.btn)
                    }
                };
                if drag {
                    unsafe {
                        ReleaseCapture();
                        SendMessageW(wh, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                    }
                } else if pressed != 0 {
                    // show the press before the action fires on button-up
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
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
                    let mut s = cb_state.borrow_mut();
                    if s.vol_drag {
                        s.vol_drag = false;
                        let (vx, _, vw, _) = l.volume();
                        let v = ((x - vx) / vw).clamp(0.0, 1.0);
                        s.cfg.volume = v;
                        s.cfg.save();
                        drop(s);
                        cb_audio.shared.set_volume(v);
                        unsafe {
                            ReleaseCapture();
                            InvalidateRect(ch, &l.bar_panel(), 0);
                        }
                        return;
                    }
                }
                {
                    let mut s = cb_state.borrow_mut();
                    if s.pressed_btn != 0 || s.pressed_row.is_some()
                        || s.pressed_nav != 0 || s.pressed_folder.is_some() {
                        s.pressed_btn = 0;
                        s.pressed_row = None;
                        s.pressed_nav = 0;
                        s.pressed_folder = None;
                        unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    }
                }
                let mut s = cb_state.borrow_mut();
                let h = hit_test(&s, &l, x, y);
                let mut redraw_main = false;
                let mut redraw_bar = false;
                let mut redraw_side = false;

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

                if h.btn == 8 {
                    let dark = !is_dark();
                    set_dark(dark);
                    unsafe { set_dwm_border(wh); }
                    s.cfg.dark = dark;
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
                if h.btn == 9 || h.btn == 14 {
                    s.immersive = if h.btn == 14 { true } else { !s.immersive };
                    if s.immersive {
                        s.lrc_y = -(s.lrc_idx.max(0) as f32) * LYR_SLOT;
                    }
                    // no mousemove follows a click: drop the lit state by hand
                    s.hover_btn = 0;
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if (10..=12).contains(&h.btn) {
                    drop(s);
                    unsafe {
                        match h.btn {
                            10 => { ShowWindow(wh, SW_MINIMIZE); }
                            11 => {
                                if IsZoomed(wh) != 0 { ShowWindow(wh, 9); }
                                else { ShowWindow(wh, 3); }
                            }
                            _ => { PostMessageW(wh, WM_CLOSE, 0, 0); }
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
                    drop(s);
                    rescan_library(&cb_state, ch);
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
                if h.btn == 17 {
                    if let Some(cur) = s.current {
                        s.toggle_like(cur);
                    }
                    // the row hearts live in the main panel, so repaint both
                    drop(s);
                    unsafe { InvalidateRect(ch, ptr::null(), 0); }
                    return;
                }
                if let Some(li) = h.letter {
                    let grid = s.view == View::Library && s.mode == Mode::Grid;
                    let view = s.view;
                    az_jump(&mut s, &l, view, grid, li);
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
                } else if h.btn == 25 {
                    // mode switch only: never interrupts what is playing
                    s.toggle_play_mode();
                    redraw_main = true;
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
                    redraw_main = true;
                } else if h.btn == 6 {
                    let m = if s.mode == Mode::Grid { Mode::List } else { Mode::Grid };
                    s.set_mode(m);
                    redraw_main = true;
                } else if h.nav == 4 {
                    s.clear_search(); s.set_view(View::Settings);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 1 {
                    // 本地音乐 is "home": drop the folder filter as well
                    s.clear_search();
                    s.set_folder_filter(None);
                    s.set_view(View::Library);
                    redraw_main = true;
                    redraw_side = true;
                }
                else if h.nav == 2 {
                    s.clear_search(); s.set_view(View::Recent);
                    redraw_main = true; redraw_side = true;
                }
                else if h.nav == 3 {
                    s.clear_search(); s.set_view(View::AllSongs);
                    redraw_main = true; redraw_side = true;
                }
                else if h.btn == 1 {
                    let p = !cb_audio.shared.playing.load(Ordering::Relaxed);
                    cb_audio.shared.playing.store(p, Ordering::Relaxed);
                    redraw_bar = true;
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
                    match s.album_of_current() {
                        Some(ai) if s.view != View::Album(ai) => s.set_view(View::Album(ai)),
                        _ => s.set_view(View::Library),
                    }
                    redraw_main = true;
                } else {
                    let (vx, vy, vw, vh) = l.volume();
                    let bx = l.main_x + 12.0;
                    let by = l.main_y + 26.0;
                    if x >= vx - 20.0 && x <= vx + vw + 10.0 && y >= vy - 12.0 && y <= vy + vh + 12.0 {
                        let vol = ((x - vx) / vw).clamp(0.0, 1.0);
                        cb_audio.shared.set_volume(vol);
                        s.cfg.volume = vol;
                        s.cfg.save();
                        redraw_bar = true;
                    } else if let Some(ci) = h.card {
                        s.set_view(View::Album(ci));
                        redraw_main = true;
                    } else if let Some(hi) = h.heart {
                        let target = if s.search_query.is_empty() {
                            s.order.get(hi).copied()
                        } else {
                            s.search_results().get(hi).copied()
                        };
                        if let Some(ti) = target {
                            s.toggle_like(ti);
                            redraw_main = true;
                            redraw_bar = true;
                        }
                    } else if let Some(ri) = h.row {
                        let target = s.visible_tracks().get(ri).copied();
                        if let Some(ti) = target {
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
                    } else if matches!(s.view, View::Album(_))
                        && ((x - bx) * (x - bx) + (y - by) * (y - by)).sqrt() < 20.0 {
                        s.set_view(View::Library);
                        redraw_main = true;
                    }
                }
                drop(s);
                unsafe {
                    if redraw_main { InvalidateRect(ch, &l.main_panel(), 0); }
                    if redraw_bar { InvalidateRect(ch, &l.bar_panel(), 0); }
                    if redraw_side { InvalidateRect(ch, &l.side_panel(), 0); }
                }
            }
            nwg::Event::OnFileDrop if handle == window_handle || handle == canvas_handle => {
                let paths = data.on_file_drop().files();
                let added = add_paths(&cb_state, &paths);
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
                if added > 0 && cb_state.borrow().current.is_none() {
                    play_at(&cb_state, &cb_audio, 0);
                }
                unsafe { InvalidateRect(ch, ptr::null(), 0); }
            }
            nwg::Event::OnKeyPress if handle == canvas_handle || handle == window_handle => {
                match data.on_key() {
                    0x20 => {
                        let p = !cb_audio.shared.playing.load(Ordering::Relaxed);
                        cb_audio.shared.playing.store(p, Ordering::Relaxed);
                        let (cw, chh) = client_size(ch);
                        let l = Layout::new(cw as f32, chh as f32);
                        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
                    }
                    0x1B => {
                        let mut s = cb_state.borrow_mut();
                        if !s.search_query.is_empty() || !s.search_input.is_empty() {
                            // escape means "leave the results" before anything else
                            s.clear_search();
                            unsafe { edit_set_text(""); }
                        } else if s.immersive {
                            s.immersive = false;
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
                    _ => {}
                }
            }
            nwg::Event::OnResize | nwg::Event::OnWindowMaximize if handle == window_handle => {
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
    state.borrow_mut().dispose_all();
    unsafe {
        back.borrow_mut().release();
        chrome.borrow_mut().release();
        imm.borrow_mut().release();
        GdiplusShutdown(token);
    }
}
