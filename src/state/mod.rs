//! 应用状态与数据模型：曲库、视图、播放队列、搜索、封面缓存。
mod cache;
mod library;
mod playlists;
mod queue;
mod scan;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use crate::config;
use crate::render::cover::{Cover, CoverDone, CoverJob};
use crate::scan::{Outcome, Progress};
use crate::flac::Track;
use crate::layout::Layout;
use crate::slider::SliderKind;
use crate::search_edit::edit_set_text;

// ---------------------------------------------------------------------------
// State + library model
// ---------------------------------------------------------------------------
/// 列表的一行：一首歌
#[derive(Clone, Copy)]
pub(crate) enum Row {
    /// tracks 的下标
    Track(usize),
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

/// 右键弹层的用途。两种菜单共用同一套弹出位置、悬停、命中与绘制，
/// 只有条目与提交动作不同——不另建一套弹层，否则又要维护两份收起逻辑。
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum CtxKind {
    /// 歌曲行右键：播放 / 下一首播放 / 复制标题
    #[default]
    Track,
    /// 详情页「加入歌单」：把该歌手 / 专辑的全部曲目加进某个歌单
    AddToPlaylist,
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
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View {
    /// 首页：Hero + 全部歌曲
    Library,
    AllSongs,
    /// 专辑总览：网格 / 列表两种布局
    Albums,
    /// 歌手总览：网格 / 列表两种布局
    Artists,
    /// 歌手详情页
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
    /// 160px「主角」封面：底栏、沉浸页、专辑页
    pub(crate) covers: HashMap<u64, Cover>,
    /// (专辑 key, 目标边长)：同一张专辑的两个尺寸是两件事
    pub(crate) pending: HashSet<(u64, i32)>,
    pub(crate) failed: HashSet<(u64, i32)>,
    /// 本帧要用到的专辑：hero / 行
    pub(crate) want: Vec<u64>,
    pub(crate) cover_gen: u64,
    pub(crate) seq: usize,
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
    /// **槽位永不回收**：删除只打标记并清空重字段，`current` / `queue` /
    /// `sel` 等下标引用因此永远指向同一首歌，不需要任何重映射。
    /// 真正回收发生在 `reload_library`（整库重建）与下次启动。
    pub(crate) alive: Vec<bool>,
    pub(crate) albums: Vec<Album>,
    /// 侧栏文件夹分组：(完整目录, 显示名, 该目录下的曲目下标)。
    /// 以前每次绘制/每次 mousemove 都对着全库 `Path::parent` + HashMap 重建一份，
    /// 现在只在 `refresh_order`（曲库变了）时重算一次。
    pub(crate) folders: Vec<(String, String, Vec<usize>)>,
    pub(crate) current: Option<usize>,
    pub(crate) view: View,
    /// 从哪个视图进的专辑页；返回键回到原地，而不是一律回本地音乐
    /// track indices of the current view, rebuilt when the view changes
    pub(crate) order: Vec<usize>,
    /// 列表行模型：每首歌一行，行首序号与它一一对应
    pub(crate) rows: Vec<Row>,
    /// 每行起始 y（内容坐标，未减滚动），与 `rows` 一一对应
    pub(crate) row_y: Vec<f32>,
    /// 每行的序号（1 起，按当前视图顺序），与 `rows` 一一对应。
    /// 列表不再画封面，行首就靠它告诉用户"第几首"。
    pub(crate) row_ord: Vec<u32>,
    /// 全部行加起来的高度
    pub(crate) rows_h: f32,
    /// index of the folder row whose remove button is hovered
    pub(crate) hover_folder: Option<usize>,
    /// index of the sidebar folder whose row is hovered
    pub(crate) hover_nav_folder: Option<usize>,
    /// 专辑总览的显示顺序（列表行 = 它的下标）
    pub(crate) album_order: Vec<usize>,
    /// 当前视图里实际出现的首字母（27 格：A-Z + #）。在 `refresh_order` 里一次算完。
    /// 以前 `az_available` 每帧、每次 mousemove 都对着全库跑一遍拼音（每个汉字一次
    /// `WideCharToMultiByte`），万首级下这是绘制线程最贵的一笔。
    pub(crate) az: [bool; 27],
    pub(crate) scroll_list: f32,
    /// 目标值；绘制读上面那个（缓动后的当前位置），滚轮只写这两个。
    /// 分开存是为了「滚动跟手但不生硬」，同时命中测试和画面对得上。
    pub(crate) scroll_list_t: f32,
    /// 滚动条淡入淡出：1 = 正在滚，见底后按帧衰减
    pub(crate) scroll_fade: f32,
    /// 指针停在滚动条上：滑块加深
    pub(crate) scroll_hover: bool,
    /// 指针停在进度轨上：轨道加粗并露出进度点
    pub(crate) hover_prog: bool,
    /// 悬浮提示的锚点（客户区坐标，指针尖端），由鼠标事件写入、绘制只读
    pub(crate) tip_x: f32,
    pub(crate) tip_y: f32,
    pub(crate) scroll_hold: u32,
    pub(crate) hover_row: Option<usize>,
    /// 歌单总览页悬停的行（只有它在悬停时露出删除键）
    pub(crate) hover_pl: Option<usize>,
    /// 侧栏歌单列表项悬停（与总览页行分开，避免两个列表互相点亮）
    pub(crate) hover_side_pl: Option<usize>,
    /// 正在改名的歌单：绘制时把标题让位给真的 EDIT 子窗口
    pub(crate) renaming: Option<usize>,
    /// 行右键菜单：`(track 下标, 弹出点 x, 弹出点 y)`。None 表示菜单关着。
    /// 菜单里有哪些项由 `ctx_kind` 决定，两者必须同时设置 / 同时清空。
    pub(crate) ctx: Option<(usize, f32, f32)>,
    /// 菜单类型：歌曲右键 / 选歌单。共用同一套弹层与命中。
    pub(crate) ctx_kind: CtxKind,
    /// 菜单里悬停 / 按下的项序号（0..=n）
    pub(crate) hover_ctx: Option<usize>,
    pub(crate) pressed_ctx: Option<usize>,
    /// 1..4 导航项（全部歌曲 / 歌手 / 专辑 / 歌单），6 = 设置，7 = 播放队列，0 = 无
    pub(crate) hover_nav: u8,
    /// 0 none, 1 play, 2 prev, 3 next, 4 play-all pill, 5 list toggle,
    /// 6 view mode, 8 theme, 9 immersive, 10..12 window buttons,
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
    /// 歌手分组（名称、曲目下标），refresh_order 时重建
    pub(crate) artist_groups: Vec<(String, Vec<usize>)>,
    /// 歌手页 / 专辑页的网格布局开关（true=网格，false=列表）
    pub(crate) artist_grid: bool,
    pub(crate) album_grid: bool,
    /// 歌手 / 专辑网格当前悬停的卡片下标
    pub(crate) hover_card: Option<usize>,
    /// 导航历史：顶栏返回 / 前进
    pub(crate) hist_back: Vec<View>,
    pub(crate) hist_fwd: Vec<View>,
    /// 外观强调色下标（0..5）
    pub(crate) accent_idx: u8,
    /// 当前输出设备信息 (采样率, 声道)，每帧由 main 从音频线程取
    pub(crate) device_rate: u32,
    pub(crate) device_ch: u32,
    /// 音频是否正在播放：绘制帧从 Audio 同步，供内容页（首页 Hero）只读
    pub(crate) playing: bool,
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
    /// 底栏「更多」菜单已砍掉：与行右键菜单重复，且 id 撞号会吞掉整窗点击。
    /// 迷你模式已砍掉（关闭 = 隐藏到托盘）。字段在 `mini` 旧版配置里没有痕迹，
    /// 这里不再保留任何分支状态。
    /// 恢复后、真正开始播放前要显示的播放位置（毫秒）；播放一开始就归零
    pub(crate) resume_ms: u64,
    /// 多选集合（track 下标）。空 = 不在多选态，此时行为与单选完全一致。
    pub(crate) sel: BTreeSet<usize>,
    /// Shift 连选的锚点（上一次点击的曲目）
    pub(crate) sel_anchor: Option<usize>,
    /// (track, timestamp) of the previous click, for manual double-click timing
    pub(crate) last_click: Option<(usize, u64)>,
    /// 正在拖动的滑块（音量 / 底栏进度 / 沉浸页进度）；None = 没在拖
    pub(crate) drag_slider: Option<SliderKind>,
    /// 静音前的音量：喇叭键切换静音 / 恢复时用
    pub(crate) vol_before_mute: f32,
    /// 拖动期间的预览位置（0..1）；None = 没在拖，时间显示跟真实进度走
    pub(crate) prog_prev: Option<f32>,
    /// 松手 seek 之后的一小段保护期：解码器还没跳到新位置时继续显示预览值，
    /// 否则进度条会"回弹到旧位置再跳过去"，看起来就是闪一下。
    pub(crate) prog_hold_until: u64,
    /// 列表视口高度（内容坐标）。由绘制帧从 `Layout` 写入，
    /// `ensure_visible` 不再用 `Layout::new(1280, 800)` 这种假窗口去猜。
    pub(crate) list_view_h: f32,
    /// 列表内容相对视口顶部的偏移（首页 Hero、详情页 Banner）；`ensure_visible` 也要算上
    pub(crate) list_top_offset: f32,
    /// button under the pressed left button, for the "click registered" feedback
    pub(crate) pressed_btn: u8,
    pub(crate) pressed_row: Option<usize>,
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
    /// (timestamp in ms, line, optional translation) of the current track
    pub(crate) lrc: Vec<crate::lyrics::LyricLine>,
    pub(crate) lrc_idx: i32,
    /// 歌单详情页的筛选词（只过滤当前歌单的显示，不改歌单内容）
    pub(crate) pl_filter: String,
    /// 正在等待删除确认的歌单下标
    pub(crate) pl_delete_ask: Option<usize>,
    /// 设置页正在录制全局快捷键的动作下标
    pub(crate) hotkey_record: Option<u8>,
    /// 沉浸页歌词显示模式下拉菜单是否展开
    pub(crate) lyric_menu: bool,
    /// 歌手 / 专辑页筛选：0 全部 / 1 无损 / 2 有封面
    pub(crate) grid_filter: u8,
    /// 轻提示 / OSD 文本，到期由 TOAST_TIMER 清理
    pub(crate) toast: Option<String>,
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
    s.cache.failed.retain(|key| s.albums.iter().any(|a| a.key == key.0));
    s.cache.want.clear();
    s.cache.cover_gen += 1;
}

impl State {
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

    /// 多选浮动条只在"曲目列表型"页面出现：队列弹窗、设置与三个总览页都不给。
    pub(crate) fn sel_bar_visible(&self) -> bool {
        if self.sel.is_empty() { return false; }
        !matches!(self.view, View::Settings | View::Playlists | View::Albums | View::Queue)
    }

    /// 队列为空时退化成"从这一首开始"（等价于单曲队列）。
    pub(crate) fn shown_elapsed_ms(&self, live: u64) -> u64 {
        if live > 0 { live } else { self.resume_ms }
    }

    pub(crate) fn dragging_volume(&self) -> bool {
        self.drag_slider == Some(SliderKind::Volume)
    }

    /// 底栏进度或沉浸页进度正在拖动。
    pub(crate) fn dragging_progress(&self) -> bool {
        matches!(self.drag_slider, Some(SliderKind::Progress | SliderKind::ImmersiveProgress))
    }

    /// 底栏进度条正在拖动（只有它弹时间提示卡片）。
    pub(crate) fn dragging_bar_progress(&self) -> bool {
        self.drag_slider == Some(SliderKind::Progress)
    }

    /// 沉浸页进度条正在拖动（旋钮保持显示）。
    pub(crate) fn dragging_immersive_progress(&self) -> bool {
        self.drag_slider == Some(SliderKind::ImmersiveProgress)
    }

    /// 进度条显示用的秒数：拖动中跟预览；松手 seek 后短暂保持预览避免回弹；
    /// 其余跟真实播放时钟。底栏与沉浸页共用，保证两处显示一致。
    pub(crate) fn progress_secs(&self, live_ms: u64) -> u32 {
        let total = self.current
            .and_then(|i| self.tracks.get(i))
            .map(|t| t.duration)
            .unwrap_or(0);
        match self.prog_prev {
            Some(p) if self.dragging_progress() => (p * total as f32) as u32,
            Some(p) if self.prog_hold_until > crate::anim::now_ms()
                && total > 0
                && (live_ms as i64 - (p * total as f32 * 1000.0) as i64).abs() > 700 =>
                (p * total as f32) as u32,
            _ => (self.shown_elapsed_ms(live_ms) / 1000) as u32,
        }
    }

    /// Toast / OSD 轻提示：同一时刻只显示一条，过期由 `step_anim` 清理。
    pub(crate) fn toast_msg(&mut self, msg: impl Into<String>, ms: u64) {
        self.toast = Some(msg.into());
        let hwnd = crate::l_hwnd();
        if !hwnd.is_null() {
            unsafe { winapi::um::winuser::SetTimer(hwnd, crate::TOAST_TIMER, ms as u32, None); }
        }
    }

    /// 普通提示：停留 2.6 秒。
    pub(crate) fn notify(&mut self, msg: impl Into<String>) {
        self.toast_msg(msg, 2600);
    }

    /// 数值 OSD（音量 / 进度等）：停留 1.2 秒。
    pub(crate) fn osd(&mut self, msg: impl Into<String>) {
        self.toast_msg(msg, 1200);
    }

    /// 按曲目断点续播：只记住有意义的中间位置；接近片尾的记录直接清掉。
    pub(crate) fn remember_position(&mut self, path: &str, ms: u64, duration: u32) {
        if path.is_empty() { return; }
        const MAX_POS: usize = 200;
        let end = duration as u64 * 1000;
        let keep = ms >= 3000 && (end == 0 || ms + 2000 < end);
        if !keep {
            self.cfg.positions.retain(|p| p.path != path);
            return;
        }
        if let Some(e) = self.cfg.positions.iter_mut().find(|p| p.path == path) {
            e.ms = ms;
        } else {
            if self.cfg.positions.len() >= MAX_POS {
                self.cfg.positions.remove(0);
            }
            self.cfg.positions.push(crate::config::TrackPos { path: path.to_string(), ms });
        }
    }

    /// 取某首歌已保存的续播位置；无效或太靠近开头/结尾时返回 0。
    pub(crate) fn saved_position(&self, path: &str, duration: u32) -> u64 {
        let Some(p) = self.cfg.positions.iter().find(|p| p.path == path) else { return 0 };
        let end = duration as u64 * 1000;
        if p.ms < 3000 || (end > 0 && p.ms + 2000 >= end) { 0 } else { p.ms }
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
            self.cfg.plays.sort_by_key(|p| std::cmp::Reverse(p.count));
            self.cfg.plays.truncate(50);
        }
    }

    /// 从队列里移除第 `i` 项。**不改变正在播放的曲目**——只是它不再属于待播序列。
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

        // 滚动：统一改时间驱动（§2.3.4）。拖拽直接写 `cur`，
        // 目标跟着变，`chase` 会重记起点但不会让位置滞后（cur == 目标时不动）。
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

    /// 列表滚轮：**立即到位**，不做缓动。
    /// 之前是「目标跳一屏、位置每帧追 45%」，快速连滚时就是猛冲加急停；
    /// 滚轮本来就该跟手，缓动只留给滚动条拖拽。
    pub(crate) fn wheel_list(&mut self, dy: f32, max: f32) {
        self.scroll_list = (self.scroll_list + dy).clamp(0.0, max);
        self.scroll_list_t = self.scroll_list;
        self.scroll_hold = 12;
    }

    /// 跳转类动作（A-Z、定位当前）：位置和目标一起给，瞬移不拖影。
    pub(crate) fn jump_list(&mut self, v: f32, max: f32) {
        self.scroll_list_t = v.clamp(0.0, max);
        self.scroll_list = self.scroll_list_t;
        self.scroll_hold = 12;
    }

    /// 并发的主角封面解码任务上限。
    const COVER_PENDING_MAX: usize = 2;
    /// 单张封面的字节上限。原图再大也不会进内存（WIC 缩放解码）
    const COVER_BYTES_MAX: u32 = 6_000_000;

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

/// 归一化歌手名：合唱只取第一位主唱；中英混排的别名统一取中文名。
/// 「王力宏&章子怡」「王力宏、章子怡」「A feat. B」都归到「王力宏」「A」；
/// 「G.E.M. 邓紫棋」「G.E.M.邓紫棋」都归到「邓紫棋」，避免同一歌手被拆成多组。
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
    let out = out.trim().to_string();
    if out.is_empty() {
        return "未知艺术家".to_string();
    }
    // 中英混排（如「G.E.M. 邓紫棋」）：只要有 CJK 字符，就只取 CJK 部分，
    // 让同一歌手的「中文名」与「别名 + 中文名」两种标签归到同一组。
    if out.chars().any(is_cjk) && out.chars().any(|c| c.is_ascii_alphabetic()) {
        let cjk: String = out.chars().filter(|c| is_cjk(*c)).collect();
        if !cjk.is_empty() {
            return cjk;
        }
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{4E00}'..='\u{9FFF}'   // CJK Unified Ideographs
        | '\u{3400}'..='\u{4DBF}' // Extension A
        | '\u{F900}'..='\u{FAFF}' // Compatibility Ideographs
        | '\u{3040}'..='\u{30FF}' // Hiragana / Katakana
        | '\u{AC00}'..='\u{D7AF}' // Hangul
    )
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

/// 封面源判定：0 = 无内嵌图，超过上限的不解码（防止坏标签撑爆内存）。
fn usable_cover(len: u32, max: u32) -> bool { len > 0 && len <= max }

/// 在一张专辑的曲目里找第一首可用封面的下标；全都没有就返回 None。
fn first_cover_index(lens: &[u32], max: u32) -> Option<usize> {
    lens.iter().position(|&len| usable_cover(len, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_cover_rejects_empty_and_oversized_tags() {
        assert!(!usable_cover(0, 6_000_000));
        assert!(usable_cover(1, 6_000_000));
        assert!(usable_cover(6_000_000, 6_000_000));
        assert!(!usable_cover(6_000_001, 6_000_000));
    }

    /// 专辑首曲没有内嵌封面时，必须继续找后面的曲目，不能整组空白。
    #[test]
    fn first_cover_index_skips_empty_and_oversized_tracks() {
        assert_eq!(first_cover_index(&[0, 0, 4096, 8192], 6000), Some(2));
        assert_eq!(first_cover_index(&[0, 0], 6000), None);
        assert_eq!(first_cover_index(&[6001, 4096], 6000), Some(1));
    }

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
    fn norm_artist_merges_cjk_with_latin_alias() {
        assert_eq!(norm_artist("G.E.M. 邓紫棋"), "邓紫棋");
        assert_eq!(norm_artist("G.E.M.邓紫棋"), "邓紫棋");
        assert_eq!(norm_artist("Adele"), "Adele");
        assert_eq!(norm_artist("S.H.E"), "S.H.E");
        assert_eq!(norm_artist("五月天 Mayday"), "五月天");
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
