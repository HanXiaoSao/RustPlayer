//! 自绘界面的命中协调器与四块面板的模块声明。
pub(crate) mod confirm;
pub(crate) mod content;
pub(crate) mod ctx;
pub(crate) mod icons;
pub(crate) mod ids;
pub(crate) mod immersive;
pub(crate) mod library;
pub(crate) mod list;
pub(crate) mod player_bar;
pub(crate) mod playlists;
pub(crate) mod queue;
pub(crate) mod scroll;
pub(crate) mod search;
pub(crate) mod selbar;
pub(crate) mod settings;
pub(crate) mod sidebar;
pub(crate) mod tip;
pub(crate) mod top_bar;
pub(crate) mod widgets;
use crate::layout::Layout;
use crate::state::State;

pub(crate) struct Hit {
    pub(crate) nav: u8,
    pub(crate) row: Option<usize>,
    /// 侧栏歌单列表项
    pub(crate) pl_item: Option<usize>,
    /// 网格卡片的索引（歌手 / 专辑）
    pub(crate) card_idx: Option<usize>,
    /// 网格卡片上的 hover 播放角标被点中：直接播放该歌手 / 专辑
    pub(crate) card_play: Option<usize>,
    /// row index whose heart was clicked
    pub(crate) heart: Option<usize>,
    /// settings row whose remove button was clicked
    pub(crate) folder: Option<usize>,
    /// sidebar folder row that was clicked
    pub(crate) nav_folder: Option<usize>,
    /// A-Z rail slot under the cursor
    pub(crate) letter: Option<usize>,
    /// 播放队列弹窗里点中的行（队列槽位下标）
    pub(crate) queue_row: Option<usize>,
    /// 队列里哪一行的「移除」被点中（弹窗与独立页共用）
    pub(crate) queue_remove: Option<usize>,
    pub(crate) btn: u8,
    /// 点了进度条时的相对位置（0..1）；由沉浸页命中写入
    pub(crate) prog: Option<f32>,
}

/// 全窗口命中：按绘制时的**同一顺序**向各面板询问，谁先截住就返回。
///
/// 顺序不能改：底栏那一段是覆盖式写入（封面命中后还会被传输按钮再覆盖一次），
/// 搜索结果 / 设置页 / A-Z 则是互斥的提前返回。改成“按矩形互斥派发”会改变语义。
pub(crate) fn hit_test(s: &State, l: &Layout, x: f32, y: f32) -> Hit {
    let mut h = Hit { nav: 0, row: None, pl_item: None, card_idx: None, card_play: None,
                     heart: None, folder: None,
                     nav_folder: None, letter: None, queue_row: None, queue_remove: None, btn: 0,
                     prog: None };
    // 关闭确认框是模态覆盖层：最先问它，点哪儿都不会穿透到底下控件
    if confirm::hit(s, l, x, y, &mut h) { return h; }
    // 右键菜单压在所有面板之上：菜单内空白吞掉，点外面收起并吃这一击
    if s.ctx.is_some() {
        match ctx::hit(s, l, x, y) {
            Some(ctx::CtxHit::Item(i)) => h.btn = ids::CTX_PLAY + i as u8,
            Some(ctx::CtxHit::Inside) => h.btn = ids::CTX_INSIDE,
            _ => h.btn = ids::CTX_OUTSIDE,
        }
        return h;
    }
    // 弹窗是覆盖层：内部先问它，外部点击只负责关闭，不穿透到底下控件
    if s.queue_open {
        if queue::hit(s, l, x, y, &mut h) { return h; }
        h.btn = ids::QUEUE_DISMISS;
        return h;
    }
    // 沉浸页是整页覆盖：只保留返回键（标题条右上角）与沉浸页自己的控件。
    // 以前没有这一层，top_bar 的 `if s.immersive { return true }` 把整页点击吞掉，
    // 沉浸页的播放/上一首/下一首/进度条一个都点不到。
    // 设置页是整窗覆盖：只走它自己的命中
    if s.view == crate::state::View::Settings {
        content::hit_settings(s, l, x, y, &mut h);
        return h;
    }
    if s.immersive {
        immersive::hit(s, l, x, y, &mut h);
        return h;
    }
    if top_bar::hit(s, l, x, y, &mut h) { return h; }
    // 网格页的网格 / 列表切换
    if s.search_query.is_empty()
        && matches!(s.view, crate::state::View::Artists | crate::state::View::Albums) {
        for (i, r) in [l.grid_tool_btn(0), l.grid_tool_btn(1)].iter().enumerate() {
            if crate::layout::rect_hit(r, x, y) {
                let right_half = i == 1;
                h.btn = match (s.view == crate::state::View::Artists, right_half) {
                (true, false) => ids::ARTIST_GRID,
                (true, true) => ids::ARTIST_LIST,
                (false, false) => ids::ALBUM_GRID,
                (false, true) => ids::ALBUM_LIST,
                };
                return h;
            }
        }
        for i in 0..3 {
            if crate::layout::rect_hit(&l.grid_filter_btn(i), x, y) {
                h.btn = ids::GRID_FILTER_BASE + i as u8;
                return h;
            }
        }
        for i in 0..2 {
            if crate::layout::rect_hit(&l.grid_sort_btn(i), x, y) {
                h.btn = ids::GRID_SORT_BASE + i as u8;
                return h;
            }
        }
    }
    // 底栏按当前滑出位置命中：收起来的那半条点不到（与绘制共用 Layout::slid）
    player_bar::hit_artwork(s, l, x, y, &mut h);
    sidebar::hit(s, l, x, y, &mut h);
    player_bar::hit_transport(s, l, x, y, &mut h);
    if content::hit_toolbar(s, l, x, y, &mut h) { return h; }
    if content::hit_mode(s, l, x, y, &mut h) { return h; }
    if content::hit_search(s, l, x, y, &mut h) { return h; }
    if content::hit_settings(s, l, x, y, &mut h) { return h; }
    if content::hit_az(s, l, x, y, &mut h) { return h; }
    // 多选浮动条浮在列表之上：先问它，避免点条子穿透到下面的行
    if selbar::hit(s, l, x, y, &mut h) { return h; }
    content::hit_locate(s, l, x, y, &mut h);
    content::hit_rows(s, l, x, y, &mut h);
    h
}
