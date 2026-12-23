//! 控制层：扫描/重扫/选目录、播放与上一首下一首、队列辅助。
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HWND, RECT};
use winapi::um::libloaderapi::{GetProcAddress, LoadLibraryW};
use winapi::um::winuser::{GetWindowRect, InvalidateRect};
use crate::config;
use crate::audio::Audio;
use crate::lyrics::load_lrc;
use crate::state::{PlayMode, State, View, rebuild_albums};

// 目录遍历搬到 `scan.rs`（纯逻辑、可在后台线程跑），这里不再重复一份。

/// 启动后台扫描：后台线程枚举 + 解析，UI 线程每帧 `State::poll_scan` 收结果。
/// 已经在扫时忽略重复触发（重扫键 / 拖入 / 启动可能同时发生）。
pub(crate) fn begin_scan(state: &Rc<RefCell<State>>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let mut s = state.borrow_mut();
    if s.scan.is_some() {
        // 已经在扫：排队，等本轮结束后 apply_scan 自动补跑（不能丢这次请求）
        s.queue_scan(paths);
        return;
    }
    let known: Vec<String> = s
        .alive
        .iter()
        .zip(s.tracks.iter())
        .filter(|(a, _)| **a)
        .map(|(_, t)| t.path.clone())
        .collect();
    let (progress, rx) = crate::scan::spawn_opts(paths.to_vec(), known, s.cfg.scan_recursive);
    s.scan = Some(crate::state::ScanJob { rx, progress });
    crate::log::info(&format!("启动后台扫描：{} 个目录/文件", paths.len()));
}

/// 同步扫描：只给命令行启动用（必须在 `play_at(start_index)` 之前把曲库备好）。
pub(crate) fn scan_now(state: &Rc<RefCell<State>>, audio: &Audio, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let (known, recursive): (Vec<String>, bool) = {
        let s = state.borrow();
        (s.tracks.iter().map(|t| t.path.clone()).collect(), s.cfg.scan_recursive)
    };
    let progress = std::sync::Arc::new(crate::scan::Progress::default());
    let out = crate::scan::run_opts(paths, &known, &progress, recursive);
    let mut s = state.borrow_mut();
    apply_scan(&mut s, audio, out);
}

/// 把扫描结果合进曲库。**必须在 UI 线程、持有 `&mut State` 时调用**；
/// 这一阶段只有内存操作，不做任何磁盘 IO，所以不会卡界面。
pub(crate) fn apply_scan(s: &mut State, audio: &Audio, out: crate::scan::Outcome) {
    let mut changed = false;

    if !out.added.is_empty() {
        // 只登记活槽位：死槽位的 path 已清空，混进来会让空字符串成为键
        let mut by: HashMap<String, usize> = s
            .tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| s.is_alive(*i))
            .map(|(i, t)| (t.path.clone(), i))
            .collect();
        for t in out.added {
            // 扫描期间可能已经被别的路径加进来了
            if by.contains_key(&t.path) {
                continue;
            }
            by.insert(t.path.clone(), s.tracks.len());
            s.push_track(t);
            changed = true;
        }
    }

    for t in out.updated {
        if let Some(i) = s.tracks.iter().position(|x| x.path == t.path) {
            s.tracks[i] = t;
            changed = true;
        }
    }

    if !out.removed.is_empty() {
        let lost = s.kill_tracks_by_path(&out.removed);
        changed = true;
        if lost {
            // 正在播的歌被删了：停掉，别出现"界面没当前曲、声音还在放"
            audio.shared.playing.store(false, Ordering::Relaxed);
            audio.shared.gen.fetch_add(1, Ordering::Relaxed);
            audio.shared.reset_for_track();
        }
    }

    if changed {
        rebuild_albums(s);
        s.refresh_order();
    }
    // 上次队列存的是路径，要等曲库就绪后才能映射回下标；`restore_queue`
    // 自己会把 `cfg.queue` 清空，所以每次调用都是安全的（第二次是空操作）。
    if !s.cfg.queue.is_empty() {
        s.restore_queue();
    }

    // 本轮扫描期间被排队的新请求（加文件夹 / 拖入）：立刻补跑一轮
    if let Some(paths) = s.pending_scan.take() {
        let known: Vec<String> = s
            .alive
            .iter()
            .zip(s.tracks.iter())
            .filter(|(a, _)| **a)
            .map(|(_, t)| t.path.clone())
            .collect();
        let (progress, rx) = crate::scan::spawn_opts(paths, known, s.cfg.scan_recursive);
        s.scan = Some(crate::state::ScanJob { rx, progress });
    }
}

/// 开屏先用 `scan.bin` 把曲库秒填出来（纯读一个文件，不遍历目录），
/// 后台扫描随后校准增删改。这样既不白等，也不会先看到空库闪一下。
pub(crate) fn load_cached_tracks(state: &Rc<RefCell<State>>) {
    let cache = crate::scan_cache::load();
    if cache.is_empty() {
        return;
    }
    let mut s = state.borrow_mut();
    if !s.tracks.is_empty() {
        return;
    }
    // 消费式转换：边转边释放缓存表，启动峰值少一份 HashMap 常驻
    let mut tracks: Vec<crate::flac::Track> =
        cache.into_iter().map(|(p, e)| e.to_track(&p)).collect();
    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    s.alive = vec![true; tracks.len()];
    s.tracks = tracks;
    rebuild_albums(&mut s);
    s.refresh_order();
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
    let p_browse = GetProcAddress(shell, c"SHBrowseForFolderW".as_ptr());
    let p_path = GetProcAddress(shell, c"SHGetPathFromIDListW".as_ptr());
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
        let p_free = GetProcAddress(ole, c"CoTaskMemFree".as_ptr());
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
            if !s.cfg.save() {
                crate::log::error("配置保存失败，已保留旧配置");
                s.notify("配置保存失败，已保留旧配置（歌单/队列未受影响）");
            }
        }
    }
    // 扫描放后台：大目录不会再卡住窗口
    begin_scan(state, &[dir]);
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}

/// 重扫：新增 / 修改 / 删除都同步（后台执行，进度显示在标题条）。
pub(crate) fn rescan_library(state: &Rc<RefCell<State>>, canvas: HWND) {
    let folders = state.borrow().cfg.folders.clone();
    if folders.is_empty() {
        return;
    }
    begin_scan(state, &folders);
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
        s.alive.clear();
        s.albums.clear();
        s.current = None;
        s.order.clear();
        s.album_order.clear();
        s.shuffle.clear();
        s.shuffle_pos = 0;
        s.cache.failed.clear();
        s.lrc.clear();
        s.lrc_idx = -1;
        s.scroll_list = 0.0;
        s.scroll_list_t = 0.0;
        s.hover_folder = None;
        s.hover_row = None;
        s.cache.cover_gen += 1; // in-flight decodes belong to the old index space
        // an album page would point at an album that no longer exists
        if matches!(s.view, View::Album(_) | View::Artist(_)) {
            s.view = View::Library;
        }
        s.refresh_order();
    }
    let folders = state.borrow().cfg.folders.clone();
    if !folders.is_empty() {
        begin_scan(state, &folders);
    }
    unsafe { InvalidateRect(canvas, ptr::null(), 0); }
}

pub(crate) fn play_at(state: &Rc<RefCell<State>>, audio: &Audio, idx: usize) {
    let mut s = state.borrow_mut();
    if !s.is_alive(idx) { return; }
    // 按曲目续播：切走前把上一首的当前进度记进路径表；下一首只有换了曲目才取续播点
    let old_current = s.current;
    let live = audio.shared.elapsed_ms();
    if let Some(old) = old_current {
        if old != idx {
            if let Some(t) = s.tracks.get(old) {
                let (path, dur) = (t.path.clone(), t.duration);
                let ms = s.shown_elapsed_ms(live);
                s.remember_position(&path, ms, dur);
            }
        }
    }
    let saved_ms = if s.cfg.resume_position && old_current != Some(idx) {
        s.tracks.get(idx)
            .map(|t| s.saved_position(&t.path, t.duration))
            .unwrap_or(0)
    } else {
        0
    };
    // 队列只跟着「从哪个列表开始播放」走：点到的歌已经在队列里（自动续播、
    // 上一首/下一首、在队列页点行）就不动它；点的是队列外的歌，才按当前列表重建。
    // 以前用 queue_key != context_key 判断，导致切视图后下一首自动播放就把队列
    // 换成了新视图的整库（搜索 32 首 → 点全部歌曲 → 队列变 241 首）。
    if !s.queue.contains(&idx) {
        s.play_all();
    }
    s.current = Some(idx);
    s.sync_shuffle_pos(idx);
    let path = s.tracks[idx].path.clone();
    // 播放计数与最近播放：只改内存，落盘交给退出时已有的 `cfg.save()`。
    s.note_play(idx);
    {
        let path = s.tracks[idx].path.clone();
        s.cfg.recent.retain(|p| p != &path);
        s.cfg.recent.insert(0, path);
        s.cfg.recent.truncate(100);
    }
    // 真正开播了：恢复位置作废，界面改看音频时钟；上一次的设备错误提示也一笔勾销
    s.resume_ms = 0;
    s.notice = None;
    // 托盘悬浮提示跟着当前曲目走（切歌即更新，不必等用户hover）
    let tip = {
        let t = &s.tracks[idx];
        if t.artist.is_empty() { t.title.clone() }
        else { format!("{} - {}", t.artist, t.title) }
    };
    s.lrc = load_lrc(&path);
    s.lrc_idx = -1;
    // 把当前行滚进视口：用真实视口高度 + 分组行位置，不再按假窗口 1280×800 猜
    s.ensure_visible(idx);
    // ReplayGain：开着就按标签衰减到统一响度。上限 1.0 —— 只衰减不放大，
    // 任何标签值都不会让样本越界削波。
    let rg = if s.cfg.replay_gain {
        let db = s.tracks.get(idx).map(|t| t.gain).unwrap_or(0.0);
        if db == 0.0 { 1.0 } else { 10f32.powf(db / 20.0).min(1.0) }
    } else {
        1.0
    };
    drop(s);
    // 先递增 gen（让旧曲目的解码立刻退出），再清时钟/缓冲，避免新曲目从旧进度开始。
    // gen 要跟 path 一起投递：解码线程若自己读 shared.gen，快速连切时会拿到更新的值，
    // 把中间那首当成当前曲目完整播完。
    let gen = audio.shared.gen.fetch_add(1, Ordering::Relaxed) + 1;
    audio.shared.reset_for_track();
    audio.shared.set_rg(rg);
    audio.shared.playing.store(true, Ordering::Relaxed);
    let _ = audio.tx.send((gen, path));
    if saved_ms > 0 {
        audio.shared.seek(saved_ms);
    }
    unsafe { crate::tray::set_tip(crate::l_hwnd(), &tip); }
    }

/// 播放 / 暂停。若刚从配置恢复、音频线程还没加载过曲目，先按**恢复位置**起播，
/// 否则只翻转 `playing`（普通暂停 / 继续）。
/// 调用方必须不持有 `State` 借用。
pub(crate) fn toggle_play(state: &Rc<RefCell<State>>, audio: &Audio) {
    let playing = audio.shared.playing.load(Ordering::Relaxed);
    if !playing {
        let (resume, cur, resume_enabled) = {
            let s = state.borrow();
            (s.resume_ms, s.current, s.cfg.resume_position)
        };
        if resume > 0 && resume_enabled {
            if let Some(ti) = cur {
                play_at(state, audio, ti);
                audio.shared.seek(resume);
                return;
            }
        }
    } else {
        // 暂停时记住当前曲目的播放进度（按曲目续播）
        let live = audio.shared.elapsed_ms();
        let mut s = state.borrow_mut();
        if let Some(t) = s.current.and_then(|i| s.tracks.get(i)) {
            let (path, dur) = (t.path.clone(), t.duration);
            let ms = s.shown_elapsed_ms(live);
            s.remember_position(&path, ms, dur);
            s.cfg.save();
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

/// 收集当前屏幕需要的 160px 封面：当前播放与详情主图、队列弹窗、当前可见列表与网格行。
/// 底栏、沉浸页、首页 Hero 共用当前曲目封面；总张数上限 18，避免把整库封面拉进内存。
pub(crate) fn want_set(s: &State, l: &crate::layout::Layout) -> Vec<u64> {
    const COVER_CAP: usize = 18;
    if !s.cfg.show_covers {
        return Vec::new();
    }
    let mut want: Vec<u64> = Vec::with_capacity(COVER_CAP);
    let mut add = |key: Option<u64>| {
        if let Some(k) = key {
            if want.len() < COVER_CAP && !want.contains(&k) {
                want.push(k);
            }
        }
    };
    let track_key = |ti: usize| -> Option<u64> { s.cover_key_for_track(ti) };

    // 1) 底栏 / 沉浸页 / 首页 Hero 共用当前曲目封面；详情页主封面
    add(s.current.and_then(track_key));
    match s.view {
        View::Album(ai) => add(s.album_key_of_idx(ai)),
        View::Artist(ai) => add(s.artist_cover_key(ai)),
        _ => {}
    }

    // 2) 右下角队列小窗里的可见行
    if s.queue_open {
        let list = s.queue_display();
        let row_h = l.queue_row_h();
        let first = (s.queue_scroll / row_h).floor().max(0.0) as usize;
        let count = (l.queue_list_h() / row_h) as usize + 2;
        for &ti in list.iter().skip(first).take(count) {
            add(track_key(ti));
        }
    }

    // 3) 主列表（搜索 / 首页 / 全部歌曲 / 详情 / 歌单 / 队列页）
    let rows_spec: Option<(&[usize], f32, f32, f32)> = if !s.search_query.trim().is_empty() {
        let list = s.search_results();
        let top = l.table_top(View::AllSongs) + crate::layout::THEAD_H;
        let vh = (l.main_y + l.main_h - 12.0 - top).max(0.0);
        Some((list, s.scroll_list, crate::layout::list_row_h(), vh))
    } else {
        match s.view {
            View::Library => {
                let off = l.home_list_top() - l.main_y;
                let first = ((s.scroll_list - off) / crate::layout::list_row_h()).floor().max(0.0) as usize;
                let count = (l.main_h / crate::layout::list_row_h()) as usize + 2;
                for &ti in s.order.iter().skip(first).take(count) {
                    add(track_key(ti));
                }
                None
            }
            View::AllSongs | View::Playlist(_) | View::PlaylistAdd(_) => {
                Some((&s.order, s.scroll_list, crate::layout::list_row_h(),
                      l.list_view_h(s.view)))
            }
            View::Artist(_) | View::Album(_) => {
                Some((&s.order, s.scroll_list, crate::layout::list_row_h(),
                      l.detail_list_h()))
            }
            View::Queue => {
                let list = s.queue_display();
                Some((list, s.scroll_list, crate::layout::queue_row_h(),
                      l.list_view_h(View::Queue)))
            }
            View::Albums => {
                let order = s.visible_album_order();
                if s.album_grid {
                    let cols = l.grid_cols(150.0).max(1);
                    let cell_h = l.grid_cell_h(cols, false);
                    let step = cell_h + 20.0;
                    let scroll = s.scroll_list;
                    let first_row = (scroll / step).floor().max(0.0) as usize;
                    let last_row = ((scroll + l.grid_view_h()) / step).ceil().max(0.0) as usize;
                    let start = first_row * cols;
                    let end = ((last_row + 1) * cols).min(order.len());
                    for i in start..end {
                        if let Some(&ai) = order.get(i) {
                            add(s.album_key_of_idx(ai));
                        }
                    }
                } else {
                    let rh = crate::layout::card_row_h();
                    let first = (s.scroll_list / rh).floor().max(0.0) as usize;
                    let count = (l.grid_view_h() / rh) as usize + 2;
                    for i in first..(first + count).min(order.len()) {
                        if let Some(&ai) = order.get(i) {
                            add(s.album_key_of_idx(ai));
                        }
                    }
                }
                None
            }
            View::Artists => {
                let order = s.visible_artist_order();
                if s.artist_grid {
                    let cols = l.grid_cols(130.0).max(1);
                    let cell_h = l.grid_cell_h(cols, true);
                    let step = cell_h + 20.0;
                    let scroll = s.scroll_list;
                    let first_row = (scroll / step).floor().max(0.0) as usize;
                    let last_row = ((scroll + l.grid_view_h()) / step).ceil().max(0.0) as usize;
                    let start = first_row * cols;
                    let end = ((last_row + 1) * cols).min(order.len());
                    for i in start..end {
                        if let Some(&ai) = order.get(i) {
                            add(s.artist_cover_key(ai));
                        }
                    }
                } else {
                    let rh = crate::layout::card_row_h();
                    let first = (s.scroll_list / rh).floor().max(0.0) as usize;
                    let count = (l.grid_view_h() / rh) as usize + 2;
                    for i in first..(first + count).min(order.len()) {
                        if let Some(&ai) = order.get(i) {
                            add(s.artist_cover_key(ai));
                        }
                    }
                }
                None
            }
            _ => None,
        }
    };
    if let Some((list, scroll, row_h, view_h)) = rows_spec {
        let first = (scroll / row_h).floor().max(0.0) as usize;
        let count = (view_h / row_h) as usize + 2;
        for &ti in list.iter().skip(first).take(count) {
            add(track_key(ti));
        }
    }
    want
}

// 扫描相关的单测在 `scan.rs`（纯逻辑模块），这里只做动作编排。
