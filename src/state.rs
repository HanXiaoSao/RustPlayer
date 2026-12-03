//! 应用状态与数据模型：曲库、视图、播放队列、搜索、排序、封面缓存。
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use crate::config;
use crate::render::cover::{Cover, CoverDone, CoverJob};
use crate::scan::{Outcome, Progress};
use crate::flac::Track;
use crate::layout::{Layout, ROW_H};
use crate::edit_set_text;

// ---------------------------------------------------------------------------
// State + library model
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode { Grid, List }

/// 列表的一行：歌手分组标题，或一首歌
#[derive(Clone, Copy)]
pub(crate) enum Row {
    /// `artist_groups` 的下标
    Header(usize),
    /// tracks 的下标
    Track(usize),
}

/// 只保留两种排序：按歌曲名、按歌手（歌手排序会插入分组标题）。
/// 旧的 "album" / "duration" 配置读入时归为歌曲名。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortKey { Title, Artist }

impl SortKey {
    pub(crate) fn label(self) -> &'static str {
        match self { SortKey::Title => "歌曲名", SortKey::Artist => "歌手" }
    }
    pub(crate) fn all() -> [SortKey; 2] {
        [SortKey::Title, SortKey::Artist]
    }
}

/// 三种播放模式，点同一个按钮按 列表循环 → 单曲循环 → 随机播放 循环切换。
/// Loop 播到列表尾回到头部继续循环（默认）；Single 反复播当前曲；
/// Shuffle 走一次性洗牌队列。原来的「顺序播放（播完即停）」已移除。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayMode {
    Loop,
    Single,
    Shuffle,
}

impl PlayMode {
    /// 单键轮换：列表循环 → 单曲循环 → 随机 → 列表循环。
    /// 底栏只留一个模式键（Apple Music 的右下角那颗），三态靠图标区分。
    pub(crate) fn next(self) -> PlayMode {
        match self {
            PlayMode::Loop => PlayMode::Single,
            PlayMode::Single => PlayMode::Shuffle,
            PlayMode::Shuffle => PlayMode::Loop,
        }
    }
    /// 对应的配置字符串（存 config.json，不用改格式版本）
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            PlayMode::Loop => "loop",
            PlayMode::Single => "single",
            PlayMode::Shuffle => "shuffle",
        }
    }
    /// 旧配置里的 "sequential" 一律归到「列表循环」，不丢用户的歌单状态
    pub(crate) fn from_str(s: &str) -> PlayMode {
        match s {
            "loop" | "sequential" => PlayMode::Loop,
            "single" => PlayMode::Single,
            "shuffle" => PlayMode::Shuffle,
            _ => PlayMode::Loop,
        }
    }
    /// 传给 glyph_mode 的图标编号
    #[allow(dead_code)]
    pub(crate) fn icon_idx(self) -> u8 {
        match self {
            PlayMode::Loop => 0,
            PlayMode::Single => 1,
            PlayMode::Shuffle => 2,
        }
    }

}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View {
    Library,
    Recent,
    AllSongs,
    /// 专辑总览：列表 / 宫格都是专辑卡（本地音乐的宫格是歌曲卡）
    Albums,
    /// 歌手视图：一行一位歌手（`State::artists` 的下标），点进去看他的歌
    Artists,
    /// 单个歌手的歌曲页：`order` 是这位歌手名下的全部曲目
    Artist(usize),
    /// 播放队列页：显示当前待播列表，功能照抄全部歌曲
    Queue,
    /// 歌单总览：列出用户自建的全部歌单，可新建 / 删除
    Playlists,
    /// 单个歌单的曲目页：可播放、移除单曲、重命名
    Playlist(usize),
    /// 「添加歌曲」选择页：曲库全量，点行尾 ＋ / ✓ 加入或移出当前歌单
    PlaylistAdd(usize),
    Album(usize),
    Settings,
}

/// 宫格画什么。布局（列表 / 宫格）和内容源是两回事，这里把内容源单独拎出来，
/// 免得"切个布局数据也跟着变"。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GridKind {
    Tracks,
    Albums,
}

#[derive(Clone)]
pub(crate) struct Album {
    pub(crate) name: String,
    /// stable runtime key: normalized album name + normalized primary artist
    pub(crate) key: u64,
    /// display artist: the only one, or 多位艺术家 when the tag disagrees
    pub(crate) artist: String,
    /// distinct artists seen on this album, in file order
    pub(crate) artists: Vec<String>,
    /// indices into State::tracks, in file order
    pub(crate) tracks: Vec<usize>,
}

/// 所有「可以重建、不该持久化」的运行时缓存。
///
/// 分组的意义：`sync_covers` / `compact_covers` 只碰这一块，调用方写
/// `s.cache.xxx` 一眼能看出「这不写盘、也能随时丢掉重算」，与 `cfg`（必须落盘）形成对照。
#[derive(Default)]
pub(crate) struct Caches {
    pub(crate) covers: HashMap<u64, Cover>,
    pub(crate) pending: HashSet<u64>,
    pub(crate) failed: HashSet<u64>,
    pub(crate) want: Vec<u64>,
    pub(crate) cover_gen: u64,
    pub(crate) seq: usize,
    /// 全窗背景渐变（上下两端）。切歌 / 换主题时重算一次
    pub(crate) bg_c1: u32,
    pub(crate) bg_c2: u32,
}

/// 后台扫描任务：`Receiver` 在 UI 线程，`Progress` 两边共享（都是原子量）。
pub(crate) struct ScanJob {
    pub(crate) rx: Receiver<Outcome>,
    pub(crate) progress: Arc<Progress>,
}

pub(crate) struct State {
    pub(crate) tracks: Vec<Track>,
    /// 与 `tracks` 等长：`false` = 已删除的槽位。
    ///
    /// **槽位永不回收**：删除只打标记并清空重字段，`current` / `queue` / `recent` /
    /// `sel` 等下标引用因此永远指向同一首歌，不需要任何重映射。
    /// 真正回收发生在 `reload_library`（整库重建）与下次启动。
    pub(crate) alive: Vec<bool>,
    pub(crate) albums: Vec<Album>,
    /// 歌手总览：(显示名, 曲目数)。只在 `refresh_order` 里重建，
    /// `View::Artist(i)` 用它的下标，`order` 再由名字过滤出来。
    pub(crate) artists: Vec<(String, usize)>,
    /// 侧栏文件夹分组：(完整目录, 显示名, 该目录下的曲目下标)。
    /// 以前每次绘制/每次 mousemove 都对着全库 `Path::parent` + HashMap 重建一份，
    /// 现在只在 `refresh_order`（曲库或排序变了）时重算一次。
    pub(crate) folders: Vec<(String, String, Vec<usize>)>,
    pub(crate) current: Option<usize>,
    pub(crate) view: View,
    /// 从哪个视图进的专辑页；返回键回到原地，而不是一律回本地音乐
    pub(crate) album_origin: View,
    /// track indices of the current view, rebuilt when the view changes
    pub(crate) order: Vec<usize>,
    /// 列表行模型：歌手排序时会在歌曲之间插入分组标题，所以行高不再统一
    pub(crate) rows: Vec<Row>,
    /// 每行起始 y（内容坐标，未减滚动），与 `rows` 一一对应
    pub(crate) row_y: Vec<f32>,
    /// 全部行加起来的高度
    pub(crate) rows_h: f32,
    /// (归一化歌手名, 该组曲目数)，供分组标题显示
    pub(crate) artist_groups: Vec<(String, usize)>,
    /// 宫格分组（仅歌手排序）：(歌手名, 起始 slot, 数量)
    pub(crate) grid_groups: Vec<(String, usize, usize)>,
    /// 每个 slot 的内容坐标 x / y（y 含分组标题占位）。
    /// x 也要打表：分组会让 slot 的列号与 `slot % cols` 不再相等。
    pub(crate) grid_slot_x: Vec<f32>,
    pub(crate) grid_slot_y: Vec<f32>,
    /// 每条分组标题的 y
    pub(crate) grid_head_y: Vec<f32>,
    pub(crate) grid_total_h: f32,
    /// 打表时的几何快照：列数 / 卡片宽，变了就重算
    pub(crate) grid_cols: usize,
    pub(crate) grid_card_w: f32,
    pub(crate) grid_dirty: bool,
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
    /// 当前视图里实际出现的首字母（27 格：A-Z + #）。在 `refresh_order` 里一次算完。
    /// 以前 `az_available` 每帧、每次 mousemove 都对着全库跑一遍拼音（每个汉字一次
    /// `WideCharToMultiByte`），万首级下这是绘制线程最贵的一笔。
    pub(crate) az: [bool; 27],
    pub(crate) scroll_grid: f32,
    pub(crate) scroll_list: f32,
    /// 目标值；绘制读上面两个（缓动后的当前位置），滚轮只写这两个。
    /// 分开存是为了「滚动跟手但不生硬」，同时命中测试和画面对得上。
    pub(crate) scroll_grid_t: f32,
    pub(crate) scroll_list_t: f32,
    /// 滚动条淡入淡出：1 = 正在滚，见底后按帧衰减
    pub(crate) scroll_fade: f32,
    pub(crate) scroll_hold: u32,
    pub(crate) hover_card: Option<usize>,
    pub(crate) hover_row: Option<usize>,
    /// 歌单总览页悬停的行（只有它在悬停时露出删除键）
    pub(crate) hover_pl: Option<usize>,
    /// 正在改名的歌单：绘制时把标题让位给真的 EDIT 子窗口
    pub(crate) renaming: Option<usize>,
    /// 行右键菜单：`(track 下标, 弹出点 x, 弹出点 y)`。None 表示菜单关着。
    pub(crate) ctx: Option<(usize, f32, f32)>,
    /// 菜单里悬停 / 按下的项序号（0..=n）
    pub(crate) hover_ctx: Option<usize>,
    pub(crate) pressed_ctx: Option<usize>,
    /// 1..5 导航项（全部歌曲 / 歌手 / 专辑 / 我喜欢 / 最近播放），6 = 设置，0 = 无
    pub(crate) hover_nav: u8,
    /// 0 none, 1 play, 2 prev, 3 next, 4 play-all pill, 5 list toggle,
    /// 6 view mode, 7 sort, 8 theme, 9 immersive, 10..12 window buttons,
    /// 13 caption, 14 bar artwork, 17 like, 20 add-folder, 22 rescan,
    /// 25 transport mode switch, 26 search field, 28 folder fold, 29 locate,
    /// 30 album back
    pub(crate) hover_btn: u8,

    /// 显式播放队列快照：play_all 时整体覆盖，切视图/清空搜索都不会改变它。
    /// 弹窗与队列页都读这里，所以「搜索新歌手 → 播放全部」会替换旧队列。
    pub(crate) queue: Vec<usize>,
    /// shuffled play order, built when shuffle is switched on
    pub(crate) shuffle: Vec<usize>,
    pub(crate) shuffle_pos: usize,
    pub(crate) play_mode: PlayMode,
    /// sidebar folder filter; None = the whole library
    pub(crate) folder_filter: Option<String>,
    /// text in the search box, and the query actually applied to the results
    pub(crate) search_input: String,
    pub(crate) search_query: String,
    /// 搜索命中表：命中一次就存下来，绘制/命中/滚轮都读这份，
    /// 不再每次 mousemove 都对全库重做 `to_lowercase` + 排序。
    pub(crate) search_hits: Vec<usize>,
    /// hovered slot of the A-Z rail
    pub(crate) hover_letter: Option<usize>,
    /// row picked with a single click; double click plays it
    pub(crate) selected: Option<usize>,
    /// 关闭确认对话框是否打开
    pub(crate) close_ask: bool,
    /// 对话框里「记住我的选择」的勾选状态
    pub(crate) close_remember: bool,
    /// 底栏「更多」菜单是否打开，以及悬停到第几项
    pub(crate) bar_menu: bool,
    pub(crate) hover_bar_menu: Option<usize>,
    /// 宫格卡片悬停缩放：当前值与目标值（1.0 → 1.025），由 `step_anim` 缓动
    pub(crate) card_scale: f32,
    pub(crate) card_scale_t: f32,
    /// 迷你模式：窗口缩成 340×120 的置顶小卡片，只画播放控制
    pub(crate) mini: bool,
    /// 恢复后、真正开始播放前要显示的播放位置（毫秒）；播放一开始就归零
    pub(crate) resume_ms: u64,
    /// 多选集合（track 下标）。空 = 不在多选态，此时行为与单选完全一致。
    pub(crate) sel: BTreeSet<usize>,
    /// Shift 连选的锚点（上一次点击的曲目）
    pub(crate) sel_anchor: Option<usize>,
    /// (track, timestamp) of the previous click, for manual double-click timing
    pub(crate) last_click: Option<(usize, u64)>,
    /// dragging the volume thumb: UI follows every move, the mixer is throttled
    pub(crate) vol_drag: bool,
    /// 底栏音量浮层是否展开（Apple Music 那样点了喇叭才出现竖向滑轨）
    pub(crate) vol_open: bool,
    /// 正在拖进度条：绘制读 `prog_prev` 预览，松手才真正 seek
    pub(crate) prog_drag: bool,
    /// 拖动期间的预览位置（0..1）；None = 没在拖，时间显示跟真实进度走
    pub(crate) prog_prev: Option<f32>,
    /// 列表视口高度（内容坐标）。由绘制帧从 `Layout` 写入，
    /// `ensure_visible` 不再用 `Layout::new(1280, 800)` 这种假窗口去猜。
    pub(crate) list_view_h: f32,
    /// button under the pressed left button, for the "click registered" feedback
    pub(crate) pressed_btn: u8,
    pub(crate) pressed_row: Option<usize>,
    /// 按下的宫格卡（槽位下标，不是专辑下标）
    pub(crate) pressed_card: Option<usize>,
    pub(crate) pressed_nav: u8,
    pub(crate) pressed_folder: Option<usize>,
    /// everything that has to survive a restart
    pub(crate) cfg: config::Config,
    /// 所有「可重建、不持久化」的运行时缓存 —— 见 `Caches`。
    pub(crate) cache: Caches,
    /// immsersive now-playing page
    pub(crate) immersive: bool,
    /// damped lyric offset inside the immersive page
    pub(crate) lrc_y: f32,
    pub(crate) anim: bool,
    /// (timestamp in ms, line) of the current track; only the active line is used
    pub(crate) lrc: Vec<(u64, String)>,
    pub(crate) lrc_idx: i32,
    /// 右下角播放队列弹窗
    pub(crate) queue_open: bool,
    pub(crate) queue_scroll: f32,
    pub(crate) queue_scroll_t: f32,
    pub(crate) queue_hover: Option<usize>,
    pub(crate) queue_pressed: Option<usize>,
    /// 弹窗里单击选中的行；双击才播放
    pub(crate) queue_selected: Option<usize>,
    /// 队列行拖拽重排：按下时记源行，移动时记落点（0..=len，>from 表示插到它后面）
    pub(crate) queue_drag: Option<usize>,
    pub(crate) queue_drop: usize,
    /// 后台扫描任务：`Some` = 正在扫（标题条画进度、Esc / 设置页按钮取消）。
    /// 结果由 `poll_scan` 取走，取走后归 `None`。
    pub(crate) scan: Option<ScanJob>,
    /// 扫描进行中被忽略的重扫请求（加文件夹 / 拖入）：本轮结束后自动补跑。
    pub(crate) pending_scan: Option<Vec<String>>,
    /// 一次性的状态提示（如音频设备断开）。显示在标题条，下一次成功起播时清除。
    pub(crate) notice: Option<String>,
    /// 设置页当前子页面：`0` = 根列表（一行一个设置项），其余是各自的独立页面
    /// （1 扫描音乐 / 2 主题 / 3 播放 / 4 关闭窗口）。
    pub(crate) settings_page: u8,
    /// 页面切换动画起点（毫秒）。换视图 / 换设置子页时刷新。
    pub(crate) anim_page_at: u64,
    /// 浮层打开动画起点（毫秒）。菜单 / 弹窗打开时刷新。
    pub(crate) anim_pop_at: u64,
    /// 按压反馈的缩放：当前值 / 起点值 / 起点时刻 / 目标值。
    /// 目标值在"按下"时是 0.97（按钮微微缩一下），松手回 1.0。
    pub(crate) press_scale: f32,
    pub(crate) press_from: f32,
    pub(crate) press_at: u64,
    pub(crate) press_target: f32,
    /// 时间驱动的滚动 / 缩放插值（§2.3.4）：每条轴 = 起点值 + 起点时刻 + 上次目标。
    pub(crate) card_from: f32,
    pub(crate) card_at: u64,
    pub(crate) card_last: f32,
    pub(crate) scroll_grid_from: f32,
    pub(crate) scroll_grid_at: u64,
    pub(crate) scroll_grid_last: f32,
    pub(crate) scroll_list_from: f32,
    pub(crate) scroll_list_at: u64,
    pub(crate) scroll_list_last: f32,
    pub(crate) queue_scroll_from: f32,
    pub(crate) queue_scroll_at: u64,
    pub(crate) queue_scroll_last: f32,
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

pub(crate) fn stable_album_key(identity: &(String, String)) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in identity.0.as_bytes().iter().chain(std::iter::once(&0)).chain(identity.1.as_bytes()) {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub(crate) fn rebuild_albums(s: &mut State) {
    s.albums.clear();
    let mut map: HashMap<(String, String), usize> = HashMap::new();
    for i in 0..s.tracks.len() {
        // 已删除的槽位不参与聚合（字段已清空，但别让它变成一个"空专辑"）
        if !s.alive.get(i).copied().unwrap_or(false) {
            continue;
        }
        let raw = s.tracks[i].album.trim().to_string();
        let album_name = norm_album(&s.tracks[i].album);
        let artist_raw = s.tracks[i].artist.trim().to_string();
        let artist = if artist_raw.is_empty() { "未知艺术家".to_string() } else { artist_raw };
        let identity = (album_name.clone(), norm_artist(&artist));
        let ai = match map.get(&identity) {
            Some(v) => *v,
            None => {
                // display the first spelling that actually appears in the tags
                let name = if raw.is_empty() { "未知专辑".to_string() } else { raw };
                s.albums.push(Album {
                    name,
                    key: stable_album_key(&identity),
                    artist: artist.clone(),
                    artists: Vec::new(),
                    tracks: Vec::new(),
                });
                let ai = s.albums.len() - 1;
                map.insert(identity, ai);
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
    // album indices may change after a rescan, but cover cache keys use
    // stable (normalized name, normalized artist) identities.
    s.cache.failed.retain(|key| s.albums.iter().any(|a| a.key == *key));
    s.cache.want.clear();
    s.cache.cover_gen += 1;
}

impl State {
    /// Everything the user can currently see: search results win, otherwise the
    /// rows of the active view.
    pub(crate) fn visible_tracks(&self) -> Vec<usize> {
        if !self.search_query.trim().is_empty() {
            return self.search_results().to_vec();
        }
        if self.view == View::Settings {
            return Vec::new();
        }
        if self.view == View::Albums {
            // 专辑总览的「播放全部」按专辑顺序把曲目摊平
            return self.album_order.iter()
                .filter_map(|&ai| self.albums.get(ai))
                .flat_map(|a| a.tracks.iter().copied())
                .collect();
        }
        if !self.order.is_empty() {
            return self.order.clone();
        }
        // 只有"整个本地音乐"才回退成全库；我喜欢/文件夹筛选为空就是空
        if matches!(self.view, View::Library | View::AllSongs) && self.folder_filter.is_none() {
            (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect()
        } else {
            Vec::new()
        }
    }

    /// True while the shuffled queue still describes the visible set.
    /// What the transport walks: exactly the rows the user can see.
    pub(crate) fn queue_source(&self) -> Vec<usize> {
        self.visible_tracks()
    }

    /// 播放队列唯一数据源：只有用户显式加入的歌。
    /// 返回切片，避免每次绘制 / 命中都 clone 一遍队列。
    pub(crate) fn queue_display(&self) -> &[usize] {
        &self.queue
    }

    pub(crate) fn queue_view(&self) -> Vec<usize> {
        if !self.queue.is_empty() {
            return self.queue.clone();
        }
        self.queue_source()
    }

    /// 把队列第 `from` 行搬到落点 `to`（0..=len，等于 from+1 视为原地）。
    /// `shuffle` 是队列的同一批下标，必须跟着移动，否则切歌顺序会和弹窗显示对不上。
    pub(crate) fn move_queue(&mut self, from: usize, to: usize) {
        let n = self.queue.len();
        if from >= n { return; }
        let to = to.min(n);
        if to == from || to == from + 1 { return; }
        let ins = if to > from { to - 1 } else { to };
        let item = self.queue.remove(from);
        self.queue.insert(ins, item);
        if self.shuffle.len() == n {
            let it = self.shuffle.remove(from);
            self.shuffle.insert(ins, it);
        }
        // 行号全变了，旧的"单击选中"没有意义
        self.queue_selected = None;
    }

    /// 下一首播放：把 `ti` 插到当前曲目之后，不动队列里其它顺序。
    // ---- 多选 ---------------------------------------------------------

    /// 当前页可见的曲目顺序（搜索结果页用搜索结果，其余用行表）。
    pub(crate) fn visible_track_seq(&self) -> Vec<usize> {
        if !self.search_query.trim().is_empty() {
            return self.search_results().to_vec();
        }
        self.rows.iter().filter_map(|r| match r {
            Row::Track(ti) => Some(*ti),
            Row::Header(_) => None,
        }).collect()
    }

    pub(crate) fn sel_clear(&mut self) {
        self.sel.clear();
        self.sel_anchor = None;
    }

    pub(crate) fn sel_toggle(&mut self, ti: usize) {
        if !self.sel.remove(&ti) {
            self.sel.insert(ti);
        }
        self.sel_anchor = Some(ti);
    }

    /// Shift 连选：锚点到目标之间的**可见顺序**整段加入选区。
    pub(crate) fn sel_range_to(&mut self, ti: usize) {
        let seq = self.visible_track_seq();
        let to = seq.iter().position(|&x| x == ti);
        let from = self.sel_anchor.and_then(|a| seq.iter().position(|&x| x == a));
        match (from, to) {
            (Some(a), Some(b)) => {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                for &x in &seq[lo..=hi] { self.sel.insert(x); }
            }
            _ => {
                self.sel.insert(ti);
                self.sel_anchor = Some(ti);
            }
        }
    }

    /// 选区按**视觉顺序**返回，批量入队后顺序与列表一致。
    pub(crate) fn sel_tracks(&self) -> Vec<usize> {
        let seq = self.visible_track_seq();
        let mut v: Vec<usize> = seq.into_iter().filter(|x| self.sel.contains(x)).collect();
        // 选区里可能还有不在当前页的曲目（切换视图后），补在后面
        for &x in &self.sel {
            if !v.contains(&x) { v.push(x); }
        }
        v
    }

    pub(crate) fn sel_count(&self) -> usize { self.sel.len() }

    /// 多选浮动条只在"曲目列表型"页面出现：宫格、队列弹窗、设置与三个总览页都不给。
    pub(crate) fn sel_bar_visible(&self) -> bool {
        if self.sel.is_empty() { return false; }
        if self.uses_grid() { return false; }
        !matches!(self.view, View::Settings | View::Playlists | View::Artists | View::Albums | View::Queue)
    }

    /// 队列为空时退化成"从这一首开始"（等价于单曲队列）。
    pub(crate) fn insert_next(&mut self, ti: usize) {
        if self.queue.is_empty() {
            self.queue = vec![ti];
            self.shuffle.clear();
            self.shuffle_pos = 0;
            return;
        }
        if self.queue.len() < 2 && self.queue[0] == ti {
            return;
        }
        let at = self.current
            .and_then(|c| self.queue.iter().position(|&x| x == c))
            .map(|p| p + 1)
            .unwrap_or(0);
        // 已经紧挨着当前曲目就不用再插一次
        if self.queue.get(at) == Some(&ti) { return; }
        self.queue.retain(|&x| x != ti);
        let at = at.min(self.queue.len());
        self.queue.insert(at, ti);
        self.queue_selected = None;
    }

    pub(crate) fn queue_max_scroll(&self, l: &Layout) -> f32 {        (self.queue_display().len() as f32 * l.queue_row_h() - l.queue_list_h()).max(0.0)
    }

    /// 队列弹窗滚轮：同 wheel_grid，立即到位。
    pub(crate) fn wheel_queue(&mut self, dy: f32, max: f32) {
        self.queue_scroll = (self.queue_scroll + dy).clamp(0.0, max);
        self.queue_scroll_t = self.queue_scroll;
        self.scroll_hold = 12;
    }

    /// 队列里当前曲目之后还剩几首；页脚用。
    /// 用当前曲目的封面重算全窗背景渐变。切歌、切换主题、封面刚解码完成时都要调。
    pub(crate) fn refresh_bg(&mut self) {
        let Some(ai) = self.album_of_current() else { return };
        let Some(key) = self.album_key_of_idx(ai) else { return };
        if let Some(c) = self.cache.covers.get(&key) {
            let (c1, c2) = crate::theme::bg_gradient(c.avg);
            self.cache.bg_c1 = c1;
            self.cache.bg_c2 = c2;
        }
    }

    // ---- 队列持久化 ---------------------------------------------------

    /// 把当前队列与位置写进配置。`live_ms` 传界面上显示的位置（音频时钟或恢复值）。
    /// 存**路径**而不是下标：曲库重扫后下标会变，路径才稳定。
    pub(crate) fn persist_queue(&mut self, live_ms: u64) {
        self.cfg.queue = self.queue.iter()
            .filter_map(|&i| self.tracks.get(i))
            .map(|t| t.path.clone())
            .collect();
        self.cfg.queue_pos = self.current
            .and_then(|c| self.queue.iter().position(|&x| x == c))
            .unwrap_or(0);
        self.cfg.queue_ms = live_ms;
    }

    /// 从配置恢复队列与播放位置。必须在曲库扫描完成之后调用（要按路径映射回下标）。
    /// 恢复的是「停在哪里」而不是「自动开始播」——启动不该突然出声。
    pub(crate) fn restore_queue(&mut self) {
        if self.cfg.queue.is_empty() { return; }
        let mut q: Vec<usize> = Vec::with_capacity(self.cfg.queue.len());
        for p in &self.cfg.queue {
            if let Some(i) = self.tracks.iter().position(|t| &t.path == p) {
                q.push(i);
            }
        }
        // 路径转成下标后立刻释放：1000 首约 100KB，不该常驻
        self.cfg.queue = Vec::new();
        let ms = self.cfg.queue_ms;
        self.cfg.queue_ms = 0;
        if q.is_empty() {
            self.cfg.queue_pos = 0;
            return;
        }
        self.queue = q;
        let pos = self.cfg.queue_pos.min(self.queue.len() - 1);
        let ti = self.queue[pos];
        self.current = Some(ti);
        self.resume_ms = ms;
        self.prog_prev = None;
        self.prog_drag = false;
        // 歌词也跟着恢复，否则底栏有歌名、沉浸页却是空的
        if let Some(t) = self.tracks.get(ti) {
            self.lrc = crate::lyrics::load_lrc(&t.path);
        }
    }

    /// 显示用的播放位置：音频时钟还没动（刚启动 / 恢复后未播）时回退到上次退出时的位置。
    pub(crate) fn shown_elapsed_ms(&self, live: u64) -> u64 {
        if live > 0 { live } else { self.resume_ms }
    }

    /// 记一次播放：只改内存，落盘交给退出时已有的 `cfg.save()`。
    /// 存路径而不是曲目名 —— 改标签后统计不会错位。
    pub(crate) fn note_play(&mut self, ti: usize) {
        let Some(t) = self.tracks.get(ti) else { return };
        let path = t.path.clone();
        if let Some(e) = self.cfg.plays.iter_mut().find(|e| e.path == path) {
            e.count = e.count.saturating_add(1);
        } else {
            self.cfg.plays.push(crate::config::PlayStat { path, count: 1 });
        }
        // 上限 50 条：设置页只展示前 5，其余留给以后做「最常播放」排序
        if self.cfg.plays.len() > 50 {
            self.cfg.plays.sort_by(|a, b| b.count.cmp(&a.count));
            self.cfg.plays.truncate(50);
        }
    }

    /// 最常播放的前 `n` 首（曲目名 + 次数）。找不到对应曲目（歌被删了）的直接跳过。
    pub(crate) fn top_played(&self, n: usize) -> Vec<(String, u32)> {
        let mut v: Vec<&crate::config::PlayStat> = self.cfg.plays.iter().collect();
        v.sort_by(|a, b| b.count.cmp(&a.count));
        v.into_iter().take(n).filter_map(|e| {
            self.tracks.iter().find(|t| t.path == e.path)
                .map(|t| (t.title.clone(), e.count))
        }).collect()
    }

    /// 从队列里移除第 `i` 项。**不改变正在播放的曲目**——只是它不再属于待播序列。
    pub(crate) fn queue_remove(&mut self, i: usize) {
        if i >= self.queue.len() { return; }
        self.queue.remove(i);
        // 下标会整体前移，落到已删除项上的高亮必须清掉，否则会指向别的歌
        if self.queue_selected == Some(i) || self.queue_selected == Some(self.queue.len()) {
            self.queue_selected = None;
        }
        if self.queue_drag == Some(i) { self.queue_drag = None; }
    }

    pub(crate) fn queue_clear(&mut self) {
        self.queue.clear();
        self.queue_selected = None;
        self.queue_drag = None;
        self.queue_scroll = 0.0;
        self.queue_scroll_t = 0.0;
    }

    pub(crate) fn queue_remaining(&self) -> usize {
        let q = self.queue_display();
        self.current
            .and_then(|c| q.iter().position(|&x| x == c))
            .map(|p| q.len().saturating_sub(p + 1))
            .unwrap_or(q.len())
    }

    /// Reshuffle the **queue**, not the visible list: the queue is what the user
    /// asked to play, and switching views must not silently replace it (playing
    /// 32 首搜索结果, then browsing 全部歌曲, used to turn the queue into 241 首).
    /// The current track is pulled to the front so flipping the mode on never
    /// jumps somewhere unrelated.
    pub(crate) fn rebuild_shuffle(&mut self) {
        let base = if self.queue.is_empty() { self.queue_source() } else { self.queue.clone() };
        let mut v = shuffled(base);
        if v.len() > 1 {
            if let Some(cur) = self.current {
                if let Some(p) = v.iter().position(|&x| x == cur) {
                    v.swap(0, p);
                }
            }
        }
        self.queue = v.clone();
        self.shuffle = v;
        self.shuffle_pos = 0;
    }

    /// Play-all: 用当前屏幕上的列表**整体覆盖**待播队列再从头播放。
    /// 搜索新歌手后点播放全部，旧队列必须被清掉，不能残留在后面。
    pub(crate) fn play_all(&mut self) -> Option<usize> {
        let v = self.visible_tracks();
        if v.is_empty() {
            return None;
        }
        if self.play_mode == PlayMode::Shuffle {
            let q = shuffled(v);
            self.queue = q.clone();
            self.shuffle = q;
        } else {
            self.queue = v;
            self.shuffle.clear();
        }
        self.shuffle_pos = 0;
        self.queue.first().copied()
    }

    /// 直接选中某个模式：重复选中同一模式不重置队列
    pub(crate) fn set_play_mode(&mut self, mode: PlayMode) {
        if self.play_mode == mode {
            return;
        }
        self.play_mode = mode;
        match self.play_mode {
            PlayMode::Shuffle => self.rebuild_shuffle(),
            PlayMode::Single => {
                // 单曲循环只改切歌行为，队列顺序不动
                self.shuffle.clear();
                self.shuffle_pos = 0;
            }
            PlayMode::Loop => {
                // 列表循环只改切歌行为：队列是用户选的歌，不能因为切换模式被整库顶掉
                self.shuffle.clear();
                self.shuffle_pos = 0;
            }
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

    /// Every path that changes the query ends here. 搜索只改"看到什么"，
    /// 不改"待播什么"——队列归用户，换搜索词后队列保持原样。
    pub(crate) fn apply_search(&mut self, q: String) {
        if q == self.search_query {
            return;
        }
        self.search_query = q;
        self.rebuild_search();
        self.scroll_list = 0.0;
        self.scroll_list_t = 0.0;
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
        self.scroll_grid_t = 0.0;
        self.scroll_list_t = 0.0;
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
    /// 命中表由 `rebuild_search` 维护，这里只读。
    pub(crate) fn search_results(&self) -> &[usize] {
        &self.search_hits
    }

    fn rebuild_search(&mut self) {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            self.search_hits.clear();
            return;
        }
        let mut v: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| {
                if !self.is_alive(i) {
                    return false;
                }
                let t = &self.tracks[i];
                t.title.to_lowercase().contains(&q)
                    || t.artist.to_lowercase().contains(&q)
                    || t.album.to_lowercase().contains(&q)
            })
            .collect();
        let tr = &self.tracks;
        // 缓存键：以前比较函数里每次都 to_lowercase，n log n 次分配
        v.sort_by_cached_key(|&i| tr[i].title.to_lowercase());
        self.search_hits = v;
    }

    /// `!visible_tracks().is_empty()` 的零分配版本。表头「播放全部」的可点状态
    /// 和空态判断每帧都要问一次，原来那版每次 clone 一个全量 Vec。
    pub(crate) fn has_visible(&self) -> bool {
        if !self.search_query.trim().is_empty() {
            return !self.search_hits.is_empty();
        }
        if self.view == View::Settings { return false; }
        // 歌单总览 / 选择页没有"播放全部"：前者不是曲目列表，后者只会加歌
        if matches!(self.view, View::Playlists | View::PlaylistAdd(_)) { return false; }
        // 歌手总览的行是歌手，不是可播放的曲目
        if self.view == View::Artists { return false; }
        if self.view == View::Albums { return !self.album_order.is_empty(); }
        if !self.order.is_empty() { return true; }
        matches!(self.view, View::Library | View::AllSongs)
            && self.folder_filter.is_none() && !self.tracks.is_empty()
    }

    // ------------------------------------------------------------------
    // 自建歌单：增（新建 / 加歌）、删（删单 / 移出单曲）、改（重命名）、查（浏览 / 搜索）
    // ------------------------------------------------------------------

    pub(crate) fn playlist_name(&self, pi: usize) -> &str {
        self.cfg.playlists.get(pi).map(|p| p.name.as_str()).unwrap_or("")
    }

    /// 新建一个空歌单并返回下标；名字自动避开重名
    pub(crate) fn new_playlist(&mut self) -> usize {
        let mut n = self.cfg.playlists.len() + 1;
        let name = loop {
            let cand = format!("我的歌单 {}", n);
            if !self.cfg.playlists.iter().any(|p| p.name == cand) { break cand; }
            n += 1;
        };
        self.cfg.playlists.push(crate::config::Playlist { name, tracks: Vec::new() });
        let pi = self.cfg.playlists.len() - 1;
        self.cfg.save();
        pi
    }

    pub(crate) fn delete_playlist(&mut self, pi: usize) {
        if pi >= self.cfg.playlists.len() { return; }
        self.cfg.playlists.remove(pi);
        self.cfg.save();
        // 视图正停在被删的歌单上时退回总览；后面的下标整体前移
        match self.view {
            View::Playlist(x) if x == pi => self.view = View::Playlists,
            View::Playlist(x) if x > pi => self.view = View::Playlist(x - 1),
            View::PlaylistAdd(x) if x == pi => self.view = View::Playlists,
            View::PlaylistAdd(x) if x > pi => self.view = View::PlaylistAdd(x - 1),
            _ => {}
        }
        self.hover_pl = None;
        self.refresh_order();
    }

    pub(crate) fn rename_playlist(&mut self, pi: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() || pi >= self.cfg.playlists.len() { return; }
        if self.cfg.playlists[pi].name == name { return; }
        self.cfg.playlists[pi].name = name.to_string();
        self.cfg.save();
    }

    /// 这首歌是否已在歌单里（命中「添加歌曲」页的 ＋ / ✓ 图标）
    pub(crate) fn in_playlist(&self, pi: usize, ti: usize) -> bool {
        let Some(t) = self.tracks.get(ti) else { return false };
        self.cfg.playlists.get(pi).map_or(false, |p| p.tracks.iter().any(|x| x == &t.path))
    }

    /// 「添加歌曲」页点行尾图标：不在就加入、已在就移出
    pub(crate) fn toggle_playlist(&mut self, pi: usize, ti: usize) {
        let Some(path) = self.tracks.get(ti).map(|t| t.path.clone()) else { return };
        let Some(pl) = self.cfg.playlists.get_mut(pi) else { return };
        match pl.tracks.iter().position(|x| x == &path) {
            Some(pos) => { pl.tracks.remove(pos); }
            None => { pl.tracks.push(path); }
        }
        self.cfg.save();
        // 歌单页正在显示它，行要立刻增删
        if matches!(self.view, View::Playlist(x) if x == pi) {
            self.refresh_order();
        }
    }

    /// 歌单页点行尾 ×：只移出，不切换
    pub(crate) fn remove_from_playlist(&mut self, pi: usize, ti: usize) {
        let Some(path) = self.tracks.get(ti).map(|t| t.path.clone()) else { return };
        let Some(pl) = self.cfg.playlists.get_mut(pi) else { return };
        if let Some(pos) = pl.tracks.iter().position(|x| x == &path) {
            pl.tracks.remove(pos);
            self.cfg.save();
            self.refresh_order();
        }
    }

    /// 排序桶：先按 A-Z 桶（中文走拼音首字母），桶内再按整串小写比较。    /// 列表顺序与右侧索引栏用**同一把尺子**，点 K 跳过去时前后都是 K 组，
    /// 而不是"字母栏按拼音、列表按 Unicode"两套顺序各走各的。
    fn sort_bucket(key: SortKey, t: &Track) -> (char, String) {
        match key {
            SortKey::Title => (first_letter(&t.title), t.title.to_lowercase()),
            // 歌手排序按**归一化**名字：合唱「王力宏&章子怡」并入「王力宏」，
            // 否则同一个歌手会被拆成两组、A-Z 也会跳错位置
            SortKey::Artist => { let n = norm_artist(&t.artist); (first_letter(&n), n.to_lowercase()) }
        }
    }

    /// A-Z bucket of a track under the active sort key.
    pub(crate) fn letter_of(&self, ti: usize) -> char {
        let t = &self.tracks[ti];
        match self.sort {
            SortKey::Artist => first_letter(&norm_artist(&t.artist)),
            SortKey::Title => first_letter(&t.title),
        }
    }

    /// 重建列表行：歌手排序时插入分组标题，其余排序是平铺歌曲行。
    /// `row_y` 存每行起始 y，所有滚动/命中/跳转都以它为准，不再假设行高恒定。
    pub(crate) fn rebuild_rows(&mut self) {
        use crate::layout::{HEADER_H, ROW_H};
        self.rows.clear();
        self.row_y.clear();
        self.artist_groups.clear();
        let mut y = 0.0f32;

        let grouped = self.sort == SortKey::Artist
            && !self.uses_grid()
            // 歌手详情页里所有行都是同一个歌手，再插分组头没有意义
            && !matches!(self.view, View::Albums | View::Settings | View::Artist(_)
                                  | View::Playlists | View::Playlist(_) | View::PlaylistAdd(_));

        if grouped {
            let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
            for &ti in &self.order {
                let name = norm_artist(&self.tracks[ti].artist);
                match groups.last_mut() {
                    Some((n, v)) if n == &name => v.push(ti),
                    _ => groups.push((name, vec![ti])),
                }
            }
            for (name, list) in groups {
                let gi = self.artist_groups.len();
                self.artist_groups.push((name, list.len()));
                self.rows.push(Row::Header(gi));
                self.row_y.push(y);
                y += HEADER_H;
                for ti in list {
                    self.rows.push(Row::Track(ti));
                    self.row_y.push(y);
                    y += ROW_H;
                }
            }
        } else {
            for (i, &ti) in self.order.iter().enumerate() {
                self.rows.push(Row::Track(ti));
                self.row_y.push(i as f32 * ROW_H);
                y = (i as f32 + 1.0) * ROW_H;
            }
        }
        self.rows_h = y;
    }

    /// 行下标的起始 y（内容坐标）
    pub(crate) fn row_top(&self, i: usize) -> f32 {
        self.row_y.get(i).copied().unwrap_or(0.0)
    }

    /// 内容坐标 y 落在哪一行（二分；标题行也算一行）
    pub(crate) fn row_at(&self, y: f32) -> usize {
        match self.row_y.binary_search_by(|v| {
            v.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    /// 当前曲目在列表里的行下标（分组标题会让行下标 ≠ order 下标）
    pub(crate) fn row_of_track(&self, ti: usize) -> Option<usize> {
        self.rows.iter().position(|r| matches!(r, Row::Track(x) if *x == ti))
    }

    /// 把某首曲子的行滚进视口（上下各留 8px）。视口高度用绘制帧写下的
    /// `list_view_h`，行位置用 `row_y` —— 歌手排序有 34px 分组标题行，
    /// 不能再按「下标 × 行高」算（旧 play_at 用假窗口 1280×800 算，跳行会错位）。
    pub(crate) fn ensure_visible(&mut self, ti: usize) {
        let Some(row) = self.row_of_track(ti) else { return };
        let top = self.row_top(row);
        let h = self.row_y.get(row + 1).copied()
            .map(|n| n - top)
            .unwrap_or_else(|| (self.rows_h - top).max(ROW_H));
        let vh = if self.list_view_h > 1.0 { self.list_view_h } else { 600.0 };
        let mut v = self.scroll_list;
        if top < v {
            v = top - 8.0;
        } else if top + h > v + vh {
            v = top + h - vh + 8.0;
        }
        v = v.max(0.0);
        if v != self.scroll_list {
            self.scroll_list = v;
            self.scroll_list_t = v;
        }
    }

    /// 行下标 → 曲目下标（分组标题行返回 None）
    pub(crate) fn track_at_row(&self, row: usize) -> Option<usize> {
        match self.rows.get(row) {
            Some(Row::Track(ti)) => Some(*ti),
            _ => None,
        }
    }

    /// 该字母在列表里对应的第一行（歌手排序时优先返回分组标题行）
    pub(crate) fn row_of_letter(&self, c: char) -> Option<usize> {
        self.rows.iter().position(|r| match r {
            Row::Header(gi) => first_letter(&self.artist_groups[*gi].0) == c,
            Row::Track(ti) => self.letter_of(*ti) == c,
        })
    }

    /// 当前滚动位置对应的字母槽位（A-Z 栏高亮用）。
    /// 只做几何 + 数组索引，不跑拼音；绘制每帧调也没有可感知成本。
    pub(crate) fn letter_at_scroll(&self, l: &crate::layout::Layout) -> Option<usize> {
        if matches!(self.view, View::Queue | View::Settings) { return None; }
        if self.uses_grid() {
            // 宫格：卡片 y 单调递增，二分找滚到顶部的那一张；再用它的专辑/曲目取字母
            let scroll = self.scroll_grid.clamp(0.0, self.grid_max_scroll(l)).round();
            let (mut lo, mut hi) = (0usize, self.grid_len());
            while lo < hi {
                let mid = (lo + hi) / 2;
                if self.grid_card_y(mid) < scroll { lo = mid + 1; } else { hi = mid; }
            }
            let slot = lo.min(self.grid_len().saturating_sub(1));
            if self.view == View::Albums {
                return self.grid_cover_of(slot).map(|_| letter_slot(self.album_letter(slot)));
            }
            return self.order.get(slot).copied()
                .map(|ti| letter_slot(self.letter_of(ti)));
        }
        // 列表：行表已按字母排好，找到滚动位置对应的行再取该行字母
        let max = (self.rows_h - l.list_view_h(self.view)).max(0.0);
        let scroll = self.scroll_list.clamp(0.0, max).round();
        let row = (scroll / l.row_h) as usize;
        match self.rows.get(row) {
            Some(Row::Header(gi)) => self.artist_groups.get(*gi)
                .map(|g| letter_slot(first_letter(&g.0))),
            Some(Row::Track(ti)) => self.tracks.get(*ti)
                .map(|_| letter_slot(self.letter_of(*ti))),
            _ => None,
        }
    }

    pub(crate) fn album_letter(&self, ai: usize) -> char {
        let a = &self.albums[ai];
        let key = if self.sort == SortKey::Artist { &a.artist } else { &a.name };
        first_letter(key)
    }

    /// A-Z 栏的可用性：跟着 `order` / `album_order` 走，视图一变就重算。
    fn rebuild_az(&mut self) {
        let mut avail = [false; 27];
        // 歌单页不提供 A-Z 跳转（顺序是用户自己排的，按字母跳会打乱阅读）；
        // 歌手总览的行也不是歌曲，A-Z 会错位到歌手名上，一律关掉
        if matches!(self.view, View::Playlists | View::Playlist(_) | View::PlaylistAdd(_)
                                | View::Artists | View::Artist(_)
                                | View::Settings | View::Queue) {
            self.az = avail;
            return;
        }
        if self.view == View::Albums {
            for i in 0..self.album_order.len() {
                avail[letter_slot(self.album_letter(self.album_order[i]))] = true;
            }
        } else {
            for i in 0..self.order.len() {
                avail[letter_slot(self.letter_of(self.order[i]))] = true;
            }
        }
        self.az = avail;
    }

    /// 侧栏文件夹分组的只读视图。数据由 `rebuild_folders` 在 `refresh_order` 里备好，
    /// 绘制与命中都读这一份，不再各算一遍。
    pub(crate) fn folder_groups(&self) -> &[(String, String, Vec<usize>)] {
        &self.folders
    }

    /// Group the library by parent directory - straight from the in-memory
    /// track list, no second index to keep in sync.
    /// Returns (full dir, display name, track indices) sorted by folder name.
    fn rebuild_folders(&mut self) {
        let mut slot: HashMap<String, usize> = HashMap::new();
        let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            if !self.is_alive(i) {
                continue;
            }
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
            g.2.sort_by_cached_key(|&i| {
                let t = &tr[i];
                let (bucket, text) = Self::sort_bucket(key, t);
                (bucket, text, t.title.to_lowercase())
            });
        }
        groups.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        self.folders = groups;
    }

    /// 槽位是否仍指向一首存在的歌。越界一律当死亡处理（旧索引不该让我们 panic）。
    pub(crate) fn is_alive(&self, i: usize) -> bool {
        self.alive.get(i).copied().unwrap_or(false)
    }

    /// 曲库真实曲目数（不含已删除的槽位）。绘制计数用它，不要用 `tracks.len()`。
    pub(crate) fn alive_count(&self) -> usize {
        self.alive.iter().filter(|b| **b).count()
    }

    /// 追加一首歌并维护 `alive`。所有新增曲目都必须走这里。
    pub(crate) fn push_track(&mut self, t: Track) {
        self.tracks.push(t);
        self.alive.push(true);
    }

    pub(crate) fn album_of_current(&self) -> Option<usize> {
        self.current.and_then(|i| self.tracks.get(i)).map(|t| t.album_idx)
    }

    pub(crate) fn album_key_of_idx(&self, ai: usize) -> Option<u64> {
        self.albums.get(ai).map(|a| a.key)
    }

    pub(crate) fn album_key_of_track(&self, ti: usize) -> Option<u64> {
        self.tracks.get(ti).and_then(|t| self.album_key_of_idx(t.album_idx))
    }

    /// Rebuild the row order for the current view, applying the sort key.
    pub(crate) fn refresh_order(&mut self) {
        // 先重建歌手表：`View::Artist(i)` 要用它的下标取名字
        self.rebuild_artists();
        let mut v: Vec<usize> = match self.view {
            View::Library => match &self.folder_filter {
                Some(dir) => (0..self.tracks.len())
                    .filter(|&i| self.is_alive(i) && dir_of(&self.tracks[i].path) == *dir)
                    .collect(),
                None => (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            },
            View::AllSongs => (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            // 歌手总览的行是"歌手"，由下面的 self.artists 驱动，不是歌曲行
            View::Artists => Vec::new(),
            View::Artist(ai) => {
                let who = self.artists.get(ai).map(|(n, _)| n.clone());
                match who {
                    Some(name) => (0..self.tracks.len())
                        .filter(|&i| self.is_alive(i)
                            && norm_artist(&self.tracks[i].artist) == name)
                        .collect(),
                    None => Vec::new(),
                }
            }
            View::Recent => self.recent.clone(),
            // 专辑总览的行由 album_order 决定，这里没有"歌曲行"
            View::Albums => Vec::new(),
            // 队列页显示真实待播顺序，不能再按排序键重排，否则和"下一首"不一致
            View::Queue => self.queue.clone(),
            // 歌单总览没有"歌曲行"；添加页列出整个曲库（整行点一下就能加）
            View::Playlists => Vec::new(),
            View::PlaylistAdd(_) => (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            // 歌单按用户添加顺序显示，不排序：排序会打乱用户自己排好的顺序
            View::Playlist(pi) => {
                let paths = self.cfg.playlists.get(pi).map(|p| p.tracks.clone())
                    .unwrap_or_default();
                let index: std::collections::HashMap<&str, usize> = self.tracks
                    .iter().enumerate().map(|(i, t)| (t.path.as_str(), i)).collect();
                paths.iter().filter_map(|p| index.get(p.as_str()).copied()).collect()
            }
            View::Album(ai) => self.albums.get(ai).map(|a| a.tracks.clone()).unwrap_or_default(),
            View::Settings => Vec::new(),
        };
        // 队列顺序即待播顺序；歌单顺序是用户自己排的；歌手详情由歌手名决定。三者都不参与排序
        if self.view != View::Queue
            && !matches!(self.view, View::Playlist(_) | View::Artist(_))
        {
            let key = self.sort;
            let tr = &self.tracks;
            v.sort_by_cached_key(|&i| {
                let t = &tr[i];
                let (bucket, text) = Self::sort_bucket(key, t);
                (bucket, text, t.title.to_lowercase())
            });
        }
        self.order = v;
        self.rebuild_rows();
        self.grid_dirty = true;
        self.hover_row = None;
        self.rebuild_album_order();
        self.rebuild_az();
        self.rebuild_folders();
        // 曲库重扫/视图切换都会改到命中集合，这里统一重算一次
        self.rebuild_search();
        // 队列只由「从某个列表开始播放」决定；切视图 / 换排序 / 改搜索都不动它
    }

    /// 歌手总览：(显示名, 曲目数)。按 `norm_artist` 归并（「A feat. B」「A & B」都算 A），
    /// 排序和列表同尺（首字母桶 + 小写名），所以顺序与 A-Z 栏一致。
    fn rebuild_artists(&mut self) {
        use std::collections::HashMap;
        let mut idx: HashMap<String, (String, usize)> = HashMap::new();
        for (ti, t) in self.tracks.iter().enumerate() {
            if !self.is_alive(ti) { continue; }
            let e = idx.entry(norm_artist(&t.artist))
                .or_insert_with(|| {
                    let d = t.artist.trim();
                    (if d.is_empty() { "未知歌手".to_string() } else { d.to_string() }, 0)
                });
            e.1 += 1;
        }
        let mut v: Vec<(String, usize)> = idx.into_values().collect();
        v.sort_by_cached_key(|(name, _)| (first_letter(name), name.to_lowercase()));
        self.artists = v;
    }

    pub(crate) fn rebuild_album_order(&mut self) {        let mut v: Vec<usize> = (0..self.albums.len()).collect();
        if let Some(dir) = &self.folder_filter {
            v.retain(|&ai| {
                self.albums[ai]
                    .tracks
                    .iter()
                    .any(|&ti| dir_of(&self.tracks[ti].path) == *dir)
            });
        }
        let key = self.sort;
        let al = &self.albums;
        v.sort_by(|&a, &b| {
            let (aa, ab) = (&al[a], &al[b]);
            match key {
                SortKey::Artist => norm_artist(&aa.artist).to_lowercase()
                    .cmp(&norm_artist(&ab.artist).to_lowercase())
                    .then_with(|| aa.name.to_lowercase().cmp(&ab.name.to_lowercase())),
                // 按歌曲名排序时，专辑总览仍按专辑名排（读起来才自然）
                SortKey::Title => aa.name.to_lowercase().cmp(&ab.name.to_lowercase()),
            }
        });
        self.album_order = v;
    }

    pub(crate) fn set_sort(&mut self, k: SortKey) {
        if self.sort != k {
            self.sort = k;
            self.refresh_order();
        }
        // 队列页排序必须改快照本身，保证显示顺序 == 待播顺序
        if self.view == View::Queue && !self.queue.is_empty() {
            let key = self.sort;
            let tr = &self.tracks;
            self.queue.sort_by_cached_key(|&i| {
                let t = &tr[i];
                let (bucket, text) = Self::sort_bucket(key, t);
                (bucket, text, t.title.to_lowercase())
            });
            self.refresh_order();
        }
        self.menu_open = false;
    }

    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode != m {
            self.mode = m;
            self.grid_dirty = true;
            // the two surfaces have their own offsets; one of them is now stale
            self.scroll_grid = 0.0;
            self.scroll_list = 0.0;
            self.scroll_grid_t = 0.0;
            self.scroll_list_t = 0.0;
            self.cfg.view_mode = match m {
                Mode::Grid => "grid".to_string(),
                Mode::List => "list".to_string(),
            };
            self.cfg.save();
            self.refresh_order();
        }
    }


    pub(crate) fn set_view(&mut self, v: View) {
        if self.view != v {
            // 换视图 = 一次页面过渡：淡入动画从这里起算（§2.3.3）
            self.anim_page_at = crate::anim::now_ms();
            // 设置子页面回到根列表：从别处再进设置时不会停在上次的子页
            if v == View::Settings {
                self.settings_page = 0;
                self.scroll_list = 0.0;
                self.scroll_list_t = 0.0;
            }
            // the folder filter belongs to 本地音乐; the other lists are global.
            // Album pages keep it so going "back" returns to the same folder.
            if matches!(v, View::AllSongs | View::Artists | View::Recent
                          | View::Albums | View::Queue | View::Playlists
                          | View::Playlist(_) | View::PlaylistAdd(_)) {
                self.folder_filter = None;
            }
            // 进入全部歌曲 / 本地音乐时恢复默认「歌曲名」。
            // 歌手页不再强制排序——用户可以在右侧菜单随时切到「歌曲名」。
            if matches!(v, View::AllSongs | View::Library) {
                self.sort = SortKey::Title;
            }
            self.view = v;
            self.hover_card = None;
            self.selected = None;
            // 换页即丢弃选区：跨页残留会让人误以为"还有别的歌被选中"
            self.sel_clear();
            // 换视图从顶部开始，和主流播放器一致；也让旧偏移不会留在新列表上
            self.scroll_grid = 0.0;
            self.scroll_list = 0.0;
            self.scroll_grid_t = 0.0;
            self.scroll_list_t = 0.0;
            self.refresh_order();
        }
    }

    /// 宫格画歌曲还是专辑：只有「专辑」入口是专辑卡，其余（本地音乐 / 全部歌曲 /
    /// 最近播放 / 我喜欢 / 文件夹筛选）都是歌曲卡。
    pub(crate) fn grid_kind(&self) -> GridKind {
        if self.view == View::Albums { GridKind::Albums } else { GridKind::Tracks }
    }

    /// 当前视图是否用宫格渲染。单张专辑页永远是列表，设置页两种都不是。
    pub(crate) fn uses_grid(&self) -> bool {
        self.mode == Mode::Grid
            && !matches!(self.view, View::Album(_) | View::Settings
                                  | View::Artists | View::Artist(_)
                                  | View::Playlists | View::Playlist(_) | View::PlaylistAdd(_))
    }

    /// 宫格里有多少张卡；绘制、命中、滚动上限共用这一个数。
    pub(crate) fn grid_len(&self) -> usize {
        match self.grid_kind() {
            GridKind::Albums => self.album_order.len(),
            GridKind::Tracks => self.order.len(),
        }
    }

    /// 宫格卡片显示的封面所属专辑。
    pub(crate) fn grid_cover_of(&self, slot: usize) -> Option<u64> {
        match self.grid_kind() {
            GridKind::Albums => self.album_order.get(slot).copied()
                .and_then(|ai| self.album_key_of_idx(ai)),
            GridKind::Tracks => self.order.get(slot)
                .copied()
                .and_then(|ti| self.album_key_of_track(ti)),
        }
    }

    /// Height of the grid *as drawn* - the visible cards, not the whole library,
    /// or the wheel would scroll into empty space. The trailing padding keeps the
    /// last row's caption clear of the player bar.
    pub(crate) fn grid_content_h(&self, l: &Layout) -> f32 {
        // 打过表就以表为准（含分组标题占位与顶部余量），四个消费者不会各算一套
        if !self.grid_slot_y.is_empty() { return self.grid_total_h + 14.0; }
        let n = self.grid_len();
        if n == 0 { return 0.0; }
        let rows = (n + l.cols - 1) / l.cols;
        rows as f32 * (l.card_h + l.gap_y) - l.gap_y + 14.0
    }

    /// 宫格的分组键：歌手排序时按**归一化歌手名**分组，与列表的组标题完全一致。
    fn grid_key(&self, slot: usize) -> String {
        match self.grid_kind() {
            GridKind::Albums => self.album_order.get(slot)
                .and_then(|&ai| self.albums.get(ai))
                .map(|a| crate::state::norm_artist(&a.artist))
                .unwrap_or_default(),
            GridKind::Tracks => self.order.get(slot)
                .and_then(|&ti| self.tracks.get(ti))
                .map(|t| crate::state::norm_artist(&t.artist))
                .unwrap_or_default(),
        }
    }

    /// 重建宫格的纵向排布：歌手排序时每个组前面插一条 34px 标题带，
    /// 组内卡片按行排、组间强制换行。结果存进 `grid_slot_y` / `grid_head_y`，
    /// 绘制、命中、滚动上限、封面预取全部读这份数据，四者永不脱节。
    ///
    /// 只在「数据变了 / 列宽变了 / 切换视图」时真正计算，其余帧是空操作。
    pub(crate) fn rebuild_grid(&mut self, l: &Layout) {
        let n = self.grid_len();
        let grouped = self.sort == SortKey::Artist && n > 0;
        if !self.grid_dirty && self.grid_cols == l.cols
            && (self.grid_card_w - l.card_w).abs() < 0.5
            && self.grid_slot_y.len() == n {
            return;
        }
        self.grid_dirty = false;
        self.grid_cols = l.cols;
        self.grid_card_w = l.card_w;
        self.grid_groups.clear();
        self.grid_slot_x.clear();
        self.grid_slot_y.clear();
        self.grid_head_y.clear();
        let x0 = l.grid_x();
        let step_x = l.card_w + l.gap_x;
        // 顶边留 8px：卡片阴影向上溢出 6px，贴着裁剪顶边会被切掉一截，看起来像"贴住标题"
        const TOP_PAD: f32 = 8.0;

        if !grouped {
            for slot in 0..n {
                let r = slot / l.cols;
                let c = slot % l.cols;
                self.grid_slot_x.push(x0 + c as f32 * step_x);
                self.grid_slot_y.push(TOP_PAD + r as f32 * (l.card_h + l.gap_y));
            }
            let rows = (n + l.cols - 1) / l.cols;
            self.grid_total_h = if rows == 0 { TOP_PAD }
                else { TOP_PAD + rows as f32 * (l.card_h + l.gap_y) - l.gap_y };
            return;
        }

        let mut y = TOP_PAD;
        let mut slot = 0usize;
        while slot < n {
            let name = self.grid_key(slot);
            let start = slot;
            while slot < n && self.grid_key(slot) == name { slot += 1; }
            let len = slot - start;
            // 组与组之间多留一点：上一组卡片的标题文字不能贴到本组的标题带上
            if !self.grid_groups.is_empty() { y += 10.0; }
            self.grid_groups.push((name, start, len));
            self.grid_head_y.push(y);
            // 标题带之后留 12px 再放卡片，否则第一排封面直接压住标题下的分割线
            y += crate::layout::HEADER_H + 12.0;
            let rows = (len + l.cols - 1) / l.cols;
            for r in 0..rows {
                let in_row = len.min((r + 1) * l.cols) - r * l.cols;
                for c in 0..in_row {
                    self.grid_slot_x.push(x0 + c as f32 * step_x);
                    self.grid_slot_y.push(y);
                }
                y += l.card_h + l.gap_y;
            }
        }
        self.grid_total_h = (y - l.gap_y).max(0.0);
    }

    /// 卡片左上角（内容坐标，未减滚动）
    pub(crate) fn grid_card_x(&self, slot: usize) -> f32 {
        self.grid_slot_x.get(slot).copied().unwrap_or(0.0)
    }

    /// 卡片在内容坐标系里的 y（含分组标题占位）。未打表时回退到均匀行高。
    pub(crate) fn grid_card_y(&self, slot: usize) -> f32 {
        self.grid_slot_y.get(slot).copied().unwrap_or(0.0)
    }

    /// 时间驱动的追赶（§2.3.4）：目标 `target` 变了就从当前值重新起算，
    /// 否则按时长 `dur` 从起点插到目标。返回 true = 还没跑完。
    #[allow(clippy::too_many_arguments)]
    fn chase(cur: &mut f32, from: &mut f32, at: &mut u64, last: &mut f32,
             target: f32, now: u64, dur: u32) -> bool {
        if (target - *last).abs() > 0.0001 {
            *from = *cur;
            *at = now;
            *last = target;
        }
        let p = crate::anim::progress(*at, now, dur);
        *cur = *from + (target - *from) * p;
        p < 1.0
    }

    /// 每帧推进一步缓动；返回 true 表示动画还没停，ticker 要继续叫醒。
    /// 只用位置追目标这一种插值，内存里没有轨迹，也没有分配。
    pub(crate) fn step_anim(&mut self) -> bool {
        let mut busy = false;
        let now = crate::anim::now_ms();

        // ---- 统一动效（§2.3.3）：时间驱动，不受帧率影响 ------------------
        // 按压反馈：按下时目标 0.97，松手回 1.0
        let target = if self.pressed_btn != 0 { 0.97 } else { 1.0 };
        if (target - self.press_target).abs() > 0.001 {
            self.press_from = self.press_scale;
            self.press_at = now;
            self.press_target = target;
        }
        let p = crate::anim::progress(self.press_at, now, crate::anim::D_TAP);
        self.press_scale = self.press_from + (self.press_target - self.press_from) * p;
        if p < 1.0 {
            busy = true;
        }
        // 页面切换 / 浮层进入的淡入还没跑完时也要继续重绘
        if crate::anim::raw_progress(self.anim_page_at, now, crate::anim::D_PAGE) < 1.0 {
            busy = true;
        }
        if crate::anim::raw_progress(self.anim_pop_at, now, crate::anim::D_POP) < 1.0 {
            busy = true;
        }

        // 滚动 / 卡片缩放：统一改时间驱动（§2.3.4）。拖拽直接写 `cur`，
        // 目标跟着变，`chase` 会重记起点但不会让位置滞后（cur == 目标时不动）。
        if Self::chase(&mut self.card_scale, &mut self.card_from, &mut self.card_at,
                       &mut self.card_last, self.card_scale_t, now, crate::anim::D_TAP) {
            busy = true;
        }
        if Self::chase(&mut self.scroll_grid, &mut self.scroll_grid_from, &mut self.scroll_grid_at,
                       &mut self.scroll_grid_last, self.scroll_grid_t, now, crate::anim::D_SLIDE) {
            busy = true;
        }
        if Self::chase(&mut self.scroll_list, &mut self.scroll_list_from, &mut self.scroll_list_at,
                       &mut self.scroll_list_last, self.scroll_list_t, now, crate::anim::D_SLIDE) {
            busy = true;
        }
        if Self::chase(&mut self.queue_scroll, &mut self.queue_scroll_from, &mut self.queue_scroll_at,
                       &mut self.queue_scroll_last, self.queue_scroll_t, now, crate::anim::D_SLIDE) {
            busy = true;
        }

        // 沉浸页歌词滚动：以前在 draw_immersive 里直接改 State（绘制不能写状态），
        // 现在统一在每帧推进里算。不在沉浸页时直接对齐目标，进场不会从 0 滑过去。
        let lyr_target = -(self.lrc_idx.max(0) as f32) * crate::layout::LYR_SLOT;
        if !self.immersive {
            self.lrc_y = lyr_target;
        } else {
            let d = lyr_target - self.lrc_y;
            if d.abs() > 0.4 {
                self.lrc_y += d * 0.15;
                busy = true;
            } else {
                self.lrc_y = lyr_target;
            }
        }

        // 滚动条：滚动时立刻亮相，停手 12 帧后淡出
        if self.scroll_hold > 0 {
            self.scroll_hold -= 1;
            self.scroll_fade = 1.0;
            busy = true;
        } else if self.scroll_fade > 0.0 {
            self.scroll_fade = (self.scroll_fade - 0.07).max(0.0);
            busy = true;
        }
        busy
    }

    /// 滚轮只动目标值，画面由 step_anim 追上去，手感不生硬。
    /// 滚轮：**立即到位，不做缓动**。
    /// 之前是「目标跳 78px、位置每帧追 45%」，快速连滚时就是猛冲加急停，
    /// 看起来像卡片在抖。滚轮本来就该跟手；缓动只留给滚动条拖拽。
    pub(crate) fn wheel_grid(&mut self, dy: f32, max: f32) {
        self.scroll_grid = (self.scroll_grid + dy).clamp(0.0, max);
        self.scroll_grid_t = self.scroll_grid;
        self.scroll_hold = 12;
    }

    /// 列表滚轮：同 wheel_grid，立即到位。
    pub(crate) fn wheel_list(&mut self, dy: f32, max: f32) {
        self.scroll_list = (self.scroll_list + dy).clamp(0.0, max);
        self.scroll_list_t = self.scroll_list;
        self.scroll_hold = 12;
    }

    /// 跳转类动作（A-Z、定位当前）：位置和目标一起给，瞬移不拖影。
    pub(crate) fn jump_grid(&mut self, v: f32, max: f32) {
        self.scroll_grid_t = v.clamp(0.0, max);
        self.scroll_grid = self.scroll_grid_t;
        self.scroll_hold = 12;
    }

    pub(crate) fn jump_list(&mut self, v: f32, max: f32) {
        self.scroll_list_t = v.clamp(0.0, max);
        self.scroll_list = self.scroll_list_t;
        self.scroll_hold = 12;
    }

    /// The one number paint / hit test / wheel all use.
    pub(crate) fn grid_max_scroll(&self, l: &Layout) -> f32 {
        (self.grid_content_h(l) - l.grid_view_h()).max(0.0)
    }

    /// 封面缓存上限（张）。每张 160×160×4 = 100KB。
    /// 一屏最多 7 列 × 4 行 ≈ 28 张，16 张时滚动中总有卡片只有灰底，
    /// 停下才慢慢填——那正是「宫格滑动抖」的观感来源。24 张 + 滚动中不派活，
    /// 稳态 +0.8MB（8.4 → 9.2MB），仍在 10MB 预算内。
    const COVER_CACHE_MAX: usize = 24;
    /// 同时解码的任务数。解码已经改成 WIC 流式（固定 64KB 缓冲、输出 100KB 瓦片），
    /// 不再有「一张原图 8MB」的瞬时峰值，所以可以并行几张把灰底快速填满。
    /// 4 张 = 400KB 峰值，换来滚动时几乎看不到空卡片。
    const COVER_PENDING_MAX: usize = 4;
    /// 单张封面的字节上限。原图再大也不会进内存（`GdipLoadImageFromStream` 会整张解出来）
    const COVER_BYTES_MAX: u32 = 6_000_000;

    /// Drain finished decodes, request missing cards, and drop everything that
    /// scrolled out of the viewport - the only place cover memory is created
    /// or released.
    pub(crate) fn sync_covers(&mut self, rx: &Receiver<CoverDone>, tx: &Sender<CoverJob>) {
        while let Ok(done) = rx.try_recv() {
            if done.gen != self.cache.cover_gen { continue; }
            self.cache.pending.remove(&done.album);
            if done.pix.is_empty() {
                // keep a record so a broken file is not re-decoded every frame
                self.cache.failed.insert(done.album);
                continue;
            }
            if !self.cache.want.contains(&done.album) { continue; }
            if let Some(c) = unsafe { Cover::new(done.pix, self.cache.seq) } {
                self.cache.seq += 1;
                // 当前曲的封面刚到：顺手刷新整窗背景渐变
                if self.album_of_current()
                    .and_then(|ai| self.album_key_of_idx(ai)) == Some(done.album) {
                    let (c1, c2) = crate::theme::bg_gradient(c.avg);
                    self.cache.bg_c1 = c1;
                    self.cache.bg_c2 = c2;
                }
                self.cache.covers.insert(done.album, c);
            }
        }

        // 列表视图的 want 只有「当前专辑」一张：此时把宫格留下的缓存全部清掉，
        // 稳态内存从 1.2MB 掉到 0.1MB。这不是每帧 churn——want 不变时这里是空操作。
        if self.cache.want.len() <= 2 {
            let stale: Vec<u64> = self.cache.covers.keys().copied()
                .filter(|k| !self.cache.want.contains(k)).collect();
            for k in stale {
                if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
            }
        }

        // 超出上限：从最老的、不在 want 里的开始淘汰
        if self.cache.covers.len() > Self::COVER_CACHE_MAX {
            let mut outside: Vec<(u64, usize)> = self.cache.covers.iter()
                .filter(|(k, _)| !self.cache.want.contains(k))
                .map(|(k, c)| (*k, c.id))
                .collect();
            outside.sort_by_key(|&(_, id)| id);
            let excess = self.cache.covers.len() - Self::COVER_CACHE_MAX;
            for (k, _) in outside.into_iter().take(excess) {
                if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
            }
        }

        // 滚动未停时不派新活：解码会和 UI 抢 CPU，滚动优先于填充。
        // 停下后（scroll == scroll_t）下一次 tick 会一次性补齐。
        let scrolling = (self.scroll_grid - self.scroll_grid_t).abs() > 0.5
            || (self.scroll_list - self.scroll_list_t).abs() > 0.5;
        if scrolling { return; }

        if self.cache.pending.len() < Self::COVER_PENDING_MAX {
            for &ai in &self.cache.want {
                if self.cache.pending.len() >= Self::COVER_PENDING_MAX { break; }
                if self.cache.covers.contains_key(&ai) || self.cache.pending.contains(&ai)
                    || self.cache.failed.contains(&ai) { continue; }
                let Some(ti) = self.albums.iter()
                    .find(|a| a.key == ai)
                    .and_then(|a| a.tracks.first())
                    .copied() else { continue };
                let t = &self.tracks[ti];
                if t.cover_len == 0 || t.cover_len > Self::COVER_BYTES_MAX { continue; }
                self.cache.pending.insert(ai);
                let _ = tx.send(CoverJob {
                    album: ai, path: t.path.clone(), offset: t.cover_offset,
                    len: t.cover_len, gen: self.cache.cover_gen,
                });
            }
        }
    }

    /// 重扫后把磁盘上已经不存在的文件标记为删除。
    ///
    /// **不移动任何下标**：只把 `alive[i]` 置 false 并清空重字段。其余引用
    /// （`current` / `queue` / `recent` / `sel` / `ctx` …）只需摘掉死亡项，
    /// 因此永远不会指到别的歌。真正回收发生在 `reload_library` 与下次启动。
    ///
    /// 返回 `true` = 当前播放的曲目被删掉了，调用方负责停掉音频。
    /// 派生表（`order` / `rows` / `albums` / `artists` / `folders` / `az` /
    /// `search_hits` / `album_order`）不在这里重建：调用方随后走
    /// `rebuild_albums` + `refresh_order`。
    pub(crate) fn kill_tracks_by_path(&mut self, gone: &HashSet<String>) -> bool {
        if gone.is_empty() {
            return false;
        }
        let mut killed = 0usize;
        for i in 0..self.tracks.len() {
            if !self.is_alive(i) || !gone.contains(&self.tracks[i].path) {
                continue;
            }
            self.alive[i] = false;
            // 清空重字段：槽位壳只占几十字节，字符串内存立刻还回去。
            // `path` 也清空 —— 之后任何按路径查找都不会再命中这个槽位。
            let t = &mut self.tracks[i];
            t.path.clear();
            t.title.clear();
            t.artist.clear();
            t.album.clear();
            t.cover_offset = 0;
            t.cover_len = 0;
            t.gain = 0.0;
            killed += 1;
        }
        if killed == 0 {
            return false;
        }

        let lost = self.current.is_some_and(|i| !self.is_alive(i));
        // 只摘死亡项，顺序与下标都不变
        let alive = &self.alive;
        let live = |i: &usize| alive.get(*i).copied().unwrap_or(false);
        self.queue.retain(live);
        self.shuffle.retain(live);
        self.recent.retain(live);
        self.sel.retain(live);
        self.current = self.current.filter(|&i| live(&i));
        self.selected = self.selected.filter(|&i| live(&i));
        self.sel_anchor = self.sel_anchor.filter(|&i| live(&i));
        self.ctx = self.ctx.filter(|(i, _, _)| live(i));
        self.last_click = self.last_click.filter(|(i, _)| live(i));
        if self.shuffle_pos >= self.shuffle.len() {
            self.shuffle_pos = 0;
        }

        // 位置型交互态（悬停/按下/拖拽）删完就不知道指谁了，一律清空
        self.queue_hover = None;
        self.queue_pressed = None;
        self.queue_drag = None;
        self.queue_drop = 0;
        self.queue_selected = None;
        self.pressed_row = None;

        lost
    }

    // ------------------------------------------------------------------
    // 后台扫描：查询进度 + 非阻塞收结果
    // ------------------------------------------------------------------

    /// 是否正在扫描。绘制（标题条进度）与命中（重扫键变取消）都读它。
    pub(crate) fn scan_running(&self) -> bool {
        self.scan.is_some()
    }

    /// (已处理, 总数)。总数在枚举结束前是 0，绘制要能容忍。
    pub(crate) fn scan_counts(&self) -> (usize, usize) {
        self.scan.as_ref().map(|j| j.progress.counts()).unwrap_or((0, 0))
    }

    pub(crate) fn scan_ratio(&self) -> f32 {
        self.scan.as_ref().map(|j| j.progress.ratio()).unwrap_or(0.0)
    }

    /// 请求取消：后台在下一个文件处停下，把已完成的部分交回来。
    pub(crate) fn cancel_scan(&mut self) {
        if let Some(j) = &self.scan {
            j.progress.cancel();
        }
    }

    /// 扫描进行中收到的重扫请求：合并路径，本轮结束后由 `apply_scan` 补跑。
    pub(crate) fn queue_scan(&mut self, paths: &[String]) {
        let slot = self.pending_scan.get_or_insert_with(Vec::new);
        for p in paths {
            if !slot.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                slot.push(p.clone());
            }
        }
    }

    /// 非阻塞收结果。拿到 `Some` 时任务已结束，`scan` 同时清空。
    pub(crate) fn poll_scan(&mut self) -> Option<Outcome> {
        let job = self.scan.as_ref()?;
        match job.rx.try_recv() {
            Ok(out) => {
                self.scan = None;
                crate::scan::ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
                Some(out)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.scan = None;
                crate::scan::ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
                None
            }
        }
    }

    /// 最小化进入紧凑模式：只留「当前专辑」一张封面（100KB），其余全丢。
    /// 曲库、队列、配置一概不动——那些是恢复播放与界面所必需的。
    pub(crate) fn compact_covers(&mut self) {
        let keep = self.album_of_current().and_then(|ai| self.album_key_of_idx(ai));
        let stale: Vec<u64> = self.cache.covers.keys().copied().filter(|k| Some(*k) != keep).collect();
        for k in stale {
            if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        self.cache.pending.clear();
    }

    pub(crate) fn dispose_all(&mut self) {
        for (_, mut c) in self.cache.covers.drain() { unsafe { c.dispose(); } }
        self.cache.pending.clear();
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

/// 归一化歌手名：合唱只取第一位主唱。
/// 「王力宏&章子怡」「王力宏、章子怡」「A feat. B」都归到「王力宏」「A」，
/// 这样同一个歌手在列表里只有一组，A-Z 也不会被拆散。
pub(crate) fn norm_artist(a: &str) -> String {
    let mut out = String::new();
    for c in a.trim().chars() {
        if matches!(c, '&' | '、' | ',' | '，' | '/' | ';' | '；' | '·') { break; }
        out.push(c);
    }
    let b = out.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i] == b' ' && (b[i + 1] | 32) == b'f' && (b[i + 2] | 32) == b'e'
            && (b[i + 3] | 32) == b'a' {
            out.truncate(i);
            break;
        }
        i += 1;
    }
    let out = out.trim();
    if out.is_empty() { "未知艺术家".to_string() } else { out.to_string() }
}

/// A-Z bucket for the index rail. Latin letters are used as-is, CJK goes through
/// the GB2312 pinyin table (`pinyin::initial_of`), and leading punctuation is
/// skipped so 《开不了口》 still lands under K instead of '#'.
pub(crate) fn first_letter(s: &str) -> char {
    for c in s.chars() {
        if c.is_whitespace() {
            continue;
        }
        if c.is_ascii_alphabetic() {
            return c.to_ascii_uppercase();
        }
        if c.is_ascii_digit() {
            return '#';
        }
        if ('\u{4e00}'..='\u{9fff}').contains(&c) {
            return crate::pinyin::initial_of(c);
        }
        // 标点 / 括号 / 表情：跳过去看下一个字
    }
    '#'
}

/// 首字母 → A-Z 栏的下标（A..Z = 0..25，其余一律进 `#`）。
fn letter_slot(c: char) -> usize {
    match c {
        'A'..='Z' => (c as u8 - b'A') as usize,
        _ => 26,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_identity_splits_same_name_by_primary_artist() {
        let a = (norm_album("Greatest Hits"), norm_artist("Artist A"));
        let b = (norm_album("Greatest Hits"), norm_artist("Artist B"));
        assert_ne!(stable_album_key(&a), stable_album_key(&b));
        assert_eq!(stable_album_key(&a), stable_album_key(&a));
    }

    /// 合唱只保留第一位主唱：这是"同一歌手被拆成两组"的根因，必须钉住。
    #[test]
    fn norm_artist_keeps_primary_of_duet() {
        assert_eq!(norm_artist("王力宏&章子怡"), "王力宏");
        assert_eq!(norm_artist("王力宏、章子怡"), "王力宏");
        assert_eq!(norm_artist("王力宏 / 章子怡"), "王力宏");
        assert_eq!(norm_artist("王力宏 · 章子怡"), "王力宏");
        assert_eq!(norm_artist("A feat. B"), "A");
        assert_eq!(norm_artist("A FEAT B"), "A");
    }

    #[test]
    fn norm_artist_keeps_plain_and_falls_back() {
        assert_eq!(norm_artist("周杰伦"), "周杰伦");
        assert_eq!(norm_artist("  marshmello  "), "marshmello");
        assert_eq!(norm_artist(""), "未知艺术家");
        assert_eq!(norm_artist("   "), "未知艺术家");
        // 只有分隔符时也应落到兜底，而不是空串
        assert_eq!(norm_artist("&"), "未知艺术家");
    }

    /// A-Z 桶必须忽略前导标点，否则《开不了口》会落到 '#'。
    #[test]
    fn first_letter_skips_leading_punctuation() {
        assert_eq!(first_letter("Alone"), 'A');
        assert_eq!(first_letter("《Alone》"), 'A');
        assert_eq!(first_letter("（Alone）"), 'A');
        // 同一首歌带不带书名号必须落在同一个桶
        assert_eq!(first_letter("开不了口"), first_letter("《开不了口》"));
        // 中文走拼音首字母：与首个汉字的桶一致
        assert_eq!(first_letter("安静"), first_letter("安"));
    }

    #[test]
    fn letter_slot_maps_non_letters_to_hash() {
        assert_eq!(letter_slot('A'), 0);
        assert_eq!(letter_slot('Z'), 25);
        assert_eq!(letter_slot('#'), 26);
        assert_eq!(letter_slot('爱'), 26);
    }
}
