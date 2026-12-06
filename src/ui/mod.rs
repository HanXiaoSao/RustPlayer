//! 自绘界面的命中协调器与四块面板的模块声明。
pub(crate) mod artists;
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
pub(crate) mod top_bar;
use crate::layout::Layout;
use crate::state::State;

pub(crate) struct Hit {
    pub(crate) nav: u8,
    pub(crate) row: Option<usize>,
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
    pub(crate) menu: Option<usize>,
    /// 主题方案选择（设置→主题）。**不走 btn id**：按钮 id 已经快用完了，
    /// 再分配一组必然撞号（上次 24..29 撞了 26 搜索框 / 28 文件夹折叠 / 29 定位）。
    pub(crate) scheme: Option<usize>,
    /// 点了进度条时的相对位置（0..1）；由沉浸页命中写入
    pub(crate) prog: Option<f32>,
}

/// 全窗口命中：按绘制时的**同一顺序**向各面板询问，谁先截住就返回。
///
/// 顺序不能改：底栏那一段是覆盖式写入（封面命中后还会被传输按钮再覆盖一次），
/// 搜索结果 / 设置页 / A-Z 则是互斥的提前返回。改成“按矩形互斥派发”会改变语义。
pub(crate) fn hit_test(s: &State, l: &Layout, x: f32, y: f32) -> Hit {
    let mut h = Hit { nav: 0, row: None, heart: None, folder: None,
                     nav_folder: None, letter: None, queue_row: None, queue_remove: None, btn: 0, menu: None,
                     scheme: None,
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
    if s.immersive {
        top_bar::hit(s, l, x, y, &mut h);
        if h.btn == 0 { immersive::hit(s, l.w, l.h, x, y, &mut h); }
        return h;
    }
    if top_bar::hit(s, l, x, y, &mut h) { return h; }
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

