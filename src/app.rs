//! 控制层：扫描/重扫/选目录、播放与上一首下一首、队列辅助。
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HWND, RECT};
use winapi::um::libloaderapi::{GetProcAddress, LoadLibraryW};
use winapi::um::winuser::{GetWindowRect, InvalidateRect};
use crate::config;
use crate::audio::Audio;
use crate::flac::{is_supported, scan_track};
use crate::layout::Layout;
use crate::lyrics::load_lrc;
use crate::state::{PlayMode, Row, State, View, rebuild_albums};

/// Depth-first walk over a music folder (all formats symphonia can decode). DirEntry::file_type does not follow
/// reparse points, so a junction pointing back up the tree cannot loop us; the
/// depth cap is the second belt for very deep libraries.
pub(crate) fn collect_audio(dir: &Path, out: &mut Vec<String>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            collect_audio(&p, out, depth + 1);
            continue;
        }
        // 任何 symphonia 能解的格式都收：flac / mp3 / m4a / aac / wav / ogg
        let p_str = p.to_string_lossy();
        if is_supported(&p_str) {
            out.push(p_str.to_string());
        }
    }
}

pub(crate) fn add_paths(state: &Rc<RefCell<State>>, paths: &[String]) -> usize {
    let mut added = 0;
    let mut s = state.borrow_mut();
    // rescanning a folder must not duplicate the rows that are already there
    let mut known: HashSet<String> = s.tracks.iter().map(|t| t.path.clone()).collect();
    // 扫描指纹缓存：只在本次调用期间驻留，函数返回即释放，稳态内存为 0
    let mut cache = crate::scan_cache::load();
    let mut cache_dirty = false;
    for p in paths {
        let path = Path::new(p);
        let mut files: Vec<String> = Vec::new();
        if path.is_dir() {
            // recursive: sub-folders are where most libraries actually live
            collect_audio(path, &mut files, 0);
            files.sort();
        } else if is_supported(p) {
            files.push(p.clone());
        }
        for f in files {
            if known.contains(&f) { continue; }
            let fp = crate::scan_cache::fingerprint(&f);
            // 指纹一致 = 文件没动过：直接用上次解析的元数据，不再打开音频
            let hit = fp.and_then(|(sz, mt)| {
                cache.get(&f)
                    .filter(|e| e.size == sz && e.mtime == mt)
                    .map(|e| e.to_track(&f))
            });
            let t = match hit {
                Some(t) => Some(t),
                None => {
                    let parsed = scan_track(&f);
                    if let (Some(tr), Some((sz, mt))) = (parsed.as_ref(), fp) {
                        cache.insert(f.clone(), crate::scan_cache::Entry::from_track(tr, sz, mt));
                        cache_dirty = true;
                    }
                    parsed
                }
            };
            if let Some(t) = t {
                known.insert(f);
                s.tracks.push(t);
                added += 1;
            }
        }
    }
    // 首次运行（缓存里还没有这些歌）时顺手补齐，第二次启动就能全命中
    if cache_dirty {
        for t in &s.tracks {
            if cache.contains_key(&t.path) { continue; }
            if let Some((sz, mt)) = crate::scan_cache::fingerprint(&t.path) {
                cache.insert(t.path.clone(),
                    crate::scan_cache::Entry::from_track(t, sz, mt));
            }
        }
        crate::scan_cache::save(&cache, &known);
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
        s.scroll_grid_t = 0.0;
        s.scroll_list_t = 0.0;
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
    // 队列只跟着「从哪个列表开始播放」走：点到的歌已经在队列里（自动续播、
    // 上一首/下一首、在队列页点行）就不动它；点的是队列外的歌，才按当前列表重建。
    // 以前用 queue_key != context_key 判断，导致切视图后下一首自动播放就把队列
    // 换成了新视图的整库（搜索 32 首 → 点全部歌曲 → 队列变 241 首）。
    if !s.queue.contains(&idx) {
        s.play_all();
    }
    s.current = Some(idx);
    s.sync_shuffle_pos(idx);
    // most-recent-first, capped so the list stays small
    s.recent.retain(|&x| x != idx);
    s.recent.insert(0, idx);
    s.recent.truncate(40);
    let path = s.tracks[idx].path.clone();
    // 播放计数：只在这里加，自动续播也会经过，所以「听了几次」是准的
    s.note_play(idx);
    // 真正开播了：恢复位置作废，界面改看音频时钟
    s.resume_ms = 0;
    // 托盘悬浮提示跟着当前曲目走（切歌即更新，不必等用户hover）
    let tip = {
        let t = &s.tracks[idx];
        if t.artist.is_empty() { t.title.clone() }
        else { format!("{} - {}", t.artist, t.title) }
    };
    s.lrc = load_lrc(&path);
    s.lrc_idx = -1;
    if s.view == View::Recent { s.refresh_order(); }
    // 把当前行滚进视口：用真实视口高度 + 分组行位置，不再按假窗口 1280×800 猜
    s.ensure_visible(idx);
    // 切歌立即换整窗背景色；封面若还没解码，`sync_covers` 会在完成时补一次
    s.refresh_bg();
    // ReplayGain：开着就按标签衰减到统一响度。上限 1.0 —— 只衰减不放大，
    // 任何标签值都不会让样本越界削波。
    let rg = if s.cfg.replay_gain {
        let db = s.tracks.get(idx).map(|t| t.gain).unwrap_or(0.0);
        if db == 0.0 { 1.0 } else { 10f32.powf(db / 20.0).min(1.0) }
    } else {
        1.0
    };
    drop(s);
    // 先递增 gen（让旧曲目的解码立刻退出），再清时钟/缓冲，避免新曲目从旧进度开始
    audio.shared.gen.fetch_add(1, Ordering::Relaxed);
    audio.shared.reset_for_track();
    audio.shared.cv.notify_all();
    audio.shared.set_rg(rg);
    audio.shared.playing.store(true, Ordering::Relaxed);
    let _ = audio.tx.send(path);
    unsafe { crate::tray::set_tip(crate::l_hwnd(), &tip); }
    }

/// 播放 / 暂停。若刚从配置恢复、音频线程还没加载过曲目，先按**恢复位置**起播，
/// 否则只翻转 `playing`（普通暂停 / 继续）。
/// 调用方必须不持有 `State` 借用。
pub(crate) fn toggle_play(state: &Rc<RefCell<State>>, audio: &Audio) {
    let playing = audio.shared.playing.load(Ordering::Relaxed);
    if !playing {
        let (resume, cur) = {
            let s = state.borrow();
            (s.resume_ms, s.current)
        };
        if resume > 0 {
            if let Some(ti) = cur {
                play_at(state, audio, ti);
                audio.shared.seek(resume);
                return;
            }
        }
    }
    audio.shared.playing.store(!playing, Ordering::Relaxed);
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
    // 单曲循环：上一首/下一首都重播当前曲
    if s.play_mode == PlayMode::Single {
        return s.current;
    }
    if let Some(i) = s.shuffle_step(forward) {
        return Some(i);
    }
    // 有显式队列快照就按它走：点过「播放全部」之后，下一首不该因为
    // 搜索被清空或视图切换而跳回别的列表
    let list = if s.queue.is_empty() { s.visible_tracks() } else { s.queue.clone() };
    let n = list.len();
    if n == 0 {
        return None;
    }
    let pos = s.current.and_then(|c| list.iter().position(|&x| x == c));
    let next = match pos {
        Some(p) => {
            let i = if forward { p + 1 } else { p + n - 1 };
            // 三种模式都是回环：列表循环到尾部回到第一首继续播
            i % n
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
    if s.uses_grid() {
        let top = -160.0;
        let bot = l.grid_view_h() + 160.0;
        for slot in 0..s.grid_len() {
            let y = s.grid_card_y(slot) - s.scroll_grid;
            if y + l.card_h > top && y < bot {
                if let Some(ai) = s.grid_cover_of(slot) { w.push(ai); }
            }
        }
    }
    // 列表视图的行首也有 30px 缩略图：收集可见行（上下各预取 2 行）的专辑。
    // 24 张缓存刚好覆盖一屏，滚动中不派活，所以不会 churn。
    if !s.uses_grid()
        && !matches!(s.view, View::Settings | View::Playlists | View::Artists | View::Albums) {
        let pad = crate::layout::ROW_H * 2.0;
        let top = -pad;
        let bot = l.list_view_h(s.view) + pad;
        for (i, row) in s.rows.iter().enumerate() {
            let Row::Track(ti) = row else { continue };
            let y = s.row_y.get(i).copied().unwrap_or(0.0) - s.scroll_list;
            if y + crate::layout::ROW_H > top && y < bot {
                if let Some(t) = s.tracks.get(*ti) { w.push(t.album_idx); }
            }
        }
    }
    w.sort_unstable();
    w.dedup();
    w
}

