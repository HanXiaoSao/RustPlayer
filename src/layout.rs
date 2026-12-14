//! 纯几何：全部矩形与锚点都从这里取，绘制与命中读同一份。
//!
//! 布局对齐设计稿：
//! - 侧栏贯穿整窗高度（宽 clamp 180..244，1200 宽时为 244）
//! - 主区顶栏 64、播放栏 104、内容区自适应
//! - 列表行高：歌曲 54、队列 60、卡片列表 62
//! - 内容区左右留白 28、顶 26
use winapi::shared::windef::RECT;
use crate::state::View;

// ---------------------------------------------------------------------------
// 尺寸常量
// ---------------------------------------------------------------------------
/// 顶栏高度
pub(crate) const TOPBAR_H: f32 = 64.0;
/// 播放栏高度
pub(crate) const BAR_H: f32 = 104.0;
/// 歌曲行高
pub(crate) const ROW_H: f32 = 54.0;
/// 队列行高
pub(crate) const QUEUE_ROW_H: f32 = 60.0;
/// 卡片列表行高（歌手/专辑/歌单）
pub(crate) const CARD_ROW_H: f32 = 62.0;
/// 内容区左右留白
pub(crate) const PAD_X: f32 = 28.0;
/// 内容区顶部留白
pub(crate) const PAD_TOP: f32 = 26.0;
/// 沉浸页歌词行距
pub(crate) const LYR_SLOT: f32 = 52.0;
/// 右键菜单
pub(crate) const CTX_W: f32 = 208.0;
pub(crate) const CTX_ITEM_H: f32 = 34.0;
/// 表格列宽：序号 / 时长
pub(crate) const COL_IDX: f32 = 36.0;
pub(crate) const COL_DUR: f32 = 50.0;
/// 侧栏
pub(crate) const SIDE_MAX: f32 = 244.0;
pub(crate) const SIDE_MIN: f32 = 180.0;

/// 兼容旧名
pub(crate) const TITLE_H: f32 = TOPBAR_H;

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) w: f32,
    pub(crate) h: f32,
    // 侧栏
    pub(crate) side_x: f32,
    pub(crate) side_y: f32,
    pub(crate) side_w: f32,
    pub(crate) side_h: f32,
    // 主区
    pub(crate) main_x: f32,
    pub(crate) main_y: f32,
    pub(crate) main_w: f32,
    pub(crate) main_h: f32,
    // 播放栏
    pub(crate) bar_x: f32,
    pub(crate) bar_y: f32,
    pub(crate) bar_w: f32,
    pub(crate) bar_h: f32,
    pub(crate) row_h: f32,
}

impl Layout {
    pub(crate) fn new(w: f32, h: f32) -> Layout {
        let side_w = (w * 0.2).clamp(SIDE_MIN, SIDE_MAX).round();
        let side_h = h;
        let main_x = side_w;
        let main_w = (w - side_w).max(200.0);
        let bar_h = BAR_H.min((h * 0.3).max(80.0));
        let bar_y = (h - bar_h).max(TOPBAR_H + 120.0);
        let main_h = (bar_y - TOPBAR_H).max(120.0);
        Layout {
            w,
            h,
            side_x: 0.0,
            side_y: 0.0,
            side_w,
            side_h,
            main_x,
            main_y: TOPBAR_H,
            main_w,
            main_h,
            bar_x: main_x,
            bar_y,
            bar_w: main_w,
            bar_h,
            row_h: ROW_H,
        }
    }

    /// 内容区左内缘
    pub(crate) fn content_left(&self) -> f32 { self.main_x + PAD_X }
    /// 内容区右内缘
    pub(crate) fn content_right(&self) -> f32 { self.main_x + self.main_w - PAD_X }
    /// 内容区内部宽度
    pub(crate) fn content_w(&self) -> f32 { (self.main_w - PAD_X * 2.0).max(80.0) }

    // -----------------------------------------------------------------------
    // 侧栏
    // -----------------------------------------------------------------------
    pub(crate) fn side_brand(&self) -> RECT {
        rect(self.side_x + 14.0, self.side_y + 22.0, self.side_w - 28.0, 34.0)
    }
    /// 导航项：从 y=78 起，行高 36，左右内边距 14/8
    pub(crate) fn nav_rect(&self, i: usize) -> RECT {
        rect(self.side_x + 14.0, self.side_y + 92.0 + i as f32 * 36.0,
             self.side_w - 28.0, 36.0)
    }
    /// 侧栏歌单折叠标题（发现 4 项之后）
    pub(crate) fn playlist_head_rect(&self) -> RECT {
        rect(self.side_x + 14.0, self.side_y + 92.0 + 36.0 * 4.0 + 14.0,
             self.side_w - 28.0, 32.0)
    }
    /// 侧栏歌单行
    pub(crate) fn playlist_row(&self, i: usize) -> RECT {
        let y = self.playlist_head_rect().bottom as f32 + 4.0 + i as f32 * 34.0;
        rect(self.side_x + 14.0, y, self.side_w - 28.0, 34.0)
    }
    /// 歌单区固定 6 行（设计稿），折叠不影响几何
    pub(crate) fn playlist_rows_capacity(&self) -> usize { 6 }
    /// 歌单列表当前显示的行数（折叠 / 不足 6 行时带动下方分组上移）
    pub(crate) fn playlist_visible_rows(&self, open: bool, count: usize) -> usize {
        if open { count.min(self.playlist_rows_capacity()) } else { 0 }
    }
    /// 侧栏文件夹折叠标题（歌单区之后，随歌单显示行数移动）
    pub(crate) fn folder_head_rect_at(&self, pl_open: bool, pl_count: usize) -> RECT {
        let rows = self.playlist_visible_rows(pl_open, pl_count);
        let y = self.playlist_head_rect().bottom as f32 + 4.0 + rows as f32 * 34.0 + 12.0;
        rect(self.side_x + 14.0, y, self.side_w - 28.0, 32.0)
    }
    /// 文件夹行
    pub(crate) fn folder_row_at(&self, head: RECT, i: usize) -> RECT {
        let y = head.bottom as f32 + 4.0 + i as f32 * 32.0;
        rect(self.side_x + 14.0, y, self.side_w - 28.0, 32.0)
    }
    pub(crate) fn folder_rows_capacity_at(&self, head: RECT) -> usize {
        let top = head.bottom as f32 + 4.0;
        let bottom = self.side_y + self.side_h - 44.0;
        (((bottom - top) / 32.0).floor().max(0.0)) as usize
    }

    // -----------------------------------------------------------------------
    // 顶栏（主区）
    // -----------------------------------------------------------------------
    /// 顶栏按钮：0 返回 / 1 前进（左），2 主题 / 3 设置 / 4 最小化 / 5 最大化 / 6 关闭（右）
    pub(crate) fn topbar_btn(&self, i: usize) -> RECT {
        let size = 30.0;
        let y = (TOPBAR_H - size) * 0.5;
        if i < 2 {
            return rect(self.main_x + 28.0 + i as f32 * (size + 4.0), y, size, size);
        }
        // 右侧 5 键：主题 / 设置 |(14px)| 最小化 / 最大化 / 关闭
        let total = 5.0 * size + 4.0 * 4.0 + 14.0;
        let x0 = self.main_x + self.main_w - 20.0 - total;
        let k = i - 2;
        let mut x = x0;
        for j in 0..k {
            x += size + if j == 1 { 14.0 } else { 4.0 };
        }
        rect(x, y, size, size)
    }
    /// 搜索框：主区左侧两个导航键之后，居中可伸缩（高度 34）
    pub(crate) fn search_box(&self) -> RECT {
        let left = self.main_x + 28.0 + 30.0 * 2.0 + 4.0 + 12.0;
        let right_limit = self.topbar_btn(2).left as f32 - 16.0;
        let w = (right_limit - left).clamp(100.0, 300.0);
        rect(left, (TOPBAR_H - 34.0) * 0.5, w, 34.0)
    }

    // -----------------------------------------------------------------------
    // 页头 / 表格
    // -----------------------------------------------------------------------
    /// 页面内容起点 y（滚动视口顶）
    pub(crate) fn view_top(&self) -> f32 { self.main_y }
    /// 页头高度（标题 + 副标题）
    pub(crate) const fn head_h(&self) -> f32 { 78.0 }
    /// 页头结束 y（表格头起点）
    pub(crate) fn table_top(&self, _view: View) -> f32 {
        self.view_top() + PAD_TOP + self.head_h()
    }
    /// 表头下方行起点
    pub(crate) fn list_top(&self, view: View) -> f32 { self.table_top(view) + 34.0 }
    /// 列表视口高度
    pub(crate) fn list_view_h(&self, view: View) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.list_top(view)).max(0.0)
    }
    /// 页头「播放全部」按钮（右侧）
    pub(crate) fn play_all_btn(&self) -> RECT {
        rect(self.content_right() - 112.0, self.view_top() + PAD_TOP + 24.0, 112.0, 34.0)
    }
    /// 表头：序号 + 歌曲 + 歌手 + 专辑 + 时长
    pub(crate) fn cols(&self) -> (f32, f32, f32, f32) {
        let x0 = self.content_left();
        let w = self.content_w();
        let dur_x = self.content_right();
        let album_w = (w * 0.26).clamp(140.0, 340.0);
        let artist_w = (w * 0.20).clamp(110.0, 260.0);
        let artist_x = dur_x - COL_DUR - 10.0 - album_w - artist_w;
        let album_x = artist_x + artist_w;
        let title_x = x0 + COL_IDX + 8.0;
        (title_x, artist_x, album_x, dur_x)
    }
    /// 首页 Hero 卡
    pub(crate) fn hero_rect(&self) -> RECT {
        let top = self.view_top() + PAD_TOP + 50.0;
        rect(self.content_left(), top, self.content_w(), 184.0)
    }
    /// 首页问候语中心 y
    pub(crate) fn home_hello_y(&self) -> f32 { self.view_top() + PAD_TOP + 17.0 }
    /// 首页「全部歌曲」标题中心 y
    pub(crate) fn home_section_cy(&self) -> f32 { self.hero_rect().bottom as f32 + 32.0 }
    /// 首页歌曲表头 y（Hero 之下）
    pub(crate) fn home_table_top(&self) -> f32 {
        self.hero_rect().bottom as f32 + 68.0
    }
    /// 首页歌曲行起点（表头之下）
    pub(crate) fn home_list_top(&self) -> f32 { self.home_table_top() + 34.0 }
    /// 首页整页滚动上限：问候 + Hero + 标题 + 表头 + 行 + 底部留白
    pub(crate) fn home_max_scroll(&self, rows: usize) -> f32 {
        let content_h = (self.home_list_top() - self.view_top())
            + rows as f32 * ROW_H + 40.0;
        (content_h - self.main_h).max(0.0)
    }

    /// A-Z 索引栏
    pub(crate) fn az_area(&self, view: View) -> RECT {
        let top = self.list_top(view);
        let h = self.list_view_h(view);
        rect(self.content_right() - 4.0, top, 18.0, (h - 12.0).max(0.0))
    }
    pub(crate) fn az_slot(&self, area: RECT, i: usize, n: usize) -> RECT {
        let h = (area.bottom - area.top) as f32 / n as f32;
        rect(area.left as f32, area.top as f32 + i as f32 * h,
             (area.right - area.left) as f32, h)
    }

    // -----------------------------------------------------------------------
    // 播放栏
    // -----------------------------------------------------------------------
    pub(crate) fn bar_ctrl_y(&self) -> f32 { self.bar_y + self.bar_h * 0.5 }
    /// 左区封面 (x, y, size)
    pub(crate) fn bar_cover(&self) -> (f32, f32, f32) {
        let cs = 60.0;
        (self.bar_x + 22.0, self.bar_y + (self.bar_h - cs) * 0.5, cs)
    }
    pub(crate) fn bar_text_x(&self) -> f32 {
        let (cx, _, cs) = self.bar_cover();
        cx + cs + 14.0
    }
    pub(crate) fn bar_text_right(&self) -> f32 {
        self.bar_x + self.bar_w * 0.36
    }
    pub(crate) fn bar_title_y(&self) -> f32 { self.bar_y + 34.0 }
    pub(crate) fn bar_sub_y(&self) -> f32 { self.bar_y + 56.0 }

    /// 传输组中心 x
    pub(crate) fn transport_cx(&self) -> f32 { self.bar_x + self.bar_w * 0.5 }
    /// 播放钮中心
    pub(crate) fn play_c(&self) -> (f32, f32) {
        (self.transport_cx(), self.bar_y + 40.0)
    }
    pub(crate) fn prev_c(&self) -> (f32, f32) { (self.play_c().0 - 60.0, self.play_c().1) }
    pub(crate) fn next_c(&self) -> (f32, f32) { (self.play_c().0 + 60.0, self.play_c().1) }
    /// 模式键在传输组最左
    pub(crate) fn mode_c(&self) -> (f32, f32) { (self.play_c().0 - 120.0, self.play_c().1) }

    /// 进度条（播放钮下方）：返回 (x, y, w, h)
    pub(crate) fn progress(&self) -> (f32, f32, f32, f32) {
        let w = (self.bar_w * 0.42).clamp(180.0, 520.0);
        let x = self.transport_cx() - w * 0.5;
        let y = self.bar_y + 78.0;
        (x, y, w, 3.0)
    }
    pub(crate) fn bar_right(&self) -> f32 { self.bar_x + self.bar_w }
    /// 右下角：展开（沉浸）键
    pub(crate) fn expand_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - 30.0, self.bar_ctrl_y())
    }
    /// 播放队列键
    pub(crate) fn list_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - 62.0, self.bar_ctrl_y())
    }
    /// 音量轨：返回 (x, y, w, h)
    pub(crate) fn volume(&self, _open: bool) -> (f32, f32, f32, f32) {
        let w = 96.0;
        let x = self.list_btn_c().0 - 24.0 - w;
        (x, self.bar_ctrl_y() - 1.5, w, 3.0)
    }
    /// 喇叭键
    pub(crate) fn vol_btn_c(&self) -> (f32, f32) {
        let (tx, ty, _, _) = self.volume(true);
        (tx - 20.0, ty + 1.5)
    }

    /// 右下角队列弹窗
    pub(crate) fn queue_rect(&self) -> RECT {
        let w = 340.0f32;
        let max_h = (self.bar_y - self.main_y - 24.0).clamp(180.0, 480.0);
        let h = max_h.min(self.h * 0.6).max(180.0);
        rect(self.main_x + self.main_w - w - 22.0, self.bar_y - h - 14.0, w, h)
    }
    pub(crate) const fn queue_header_h(&self) -> f32 { 54.0 }
    pub(crate) fn queue_row_h(&self) -> f32 { 52.0 }
    pub(crate) fn queue_list_top(&self) -> f32 {
        self.queue_rect().top as f32 + self.queue_header_h()
    }
    pub(crate) fn queue_list_h(&self) -> f32 {
        let r = self.queue_rect();
        ((r.bottom - r.top) as f32 - self.queue_header_h() - 8.0).max(0.0)
    }
    pub(crate) fn queue_close_btn(&self) -> RECT {
        let r = self.queue_rect();
        rect(r.right as f32 - 40.0, r.top as f32 + 13.0, 28.0, 28.0)
    }
    pub(crate) fn queue_clear_btn(&self) -> RECT {
        let r = self.queue_rect();
        rect(r.right as f32 - 92.0, r.top as f32 + 14.0, 44.0, 26.0)
    }
    /// 队列独立页右上角「清空」
    pub(crate) fn queue_page_clear_btn(&self) -> RECT {
        rect(self.content_right() - 78.0, self.view_top() + PAD_TOP + 22.0, 78.0, 34.0)
    }
    /// 队列页「保存为歌单」
    pub(crate) fn queue_save_btn(&self) -> RECT {
        let r = self.queue_page_clear_btn();
        rect(r.left as f32 - 8.0 - 112.0, r.top as f32, 112.0, 34.0)
    }

    // -----------------------------------------------------------------------
    // 卡片网格（歌手 / 专辑）
    // -----------------------------------------------------------------------
    pub(crate) fn grid_cols(&self, min_w: f32) -> usize {
        let avail = self.content_w();
        (((avail + 16.0) / (min_w + 16.0)).floor() as usize).max(1)
    }
    /// 网格页标题中心 / 引导文字 / 小标题中心
    pub(crate) fn grid_title_y(&self) -> f32 { self.view_top() + PAD_TOP + 17.0 }
    pub(crate) fn grid_lead_y(&self) -> f32 { self.grid_title_y() + 30.0 }
    pub(crate) fn grid_sub_y(&self) -> f32 { self.grid_lead_y() + 34.0 }
    /// 网格 / 列表内容起点
    pub(crate) fn grid_area_top(&self) -> f32 { self.grid_sub_y() + 22.0 }
    /// 网格页工具按钮（0 网格 / 1 列表）
    pub(crate) fn grid_tool_btn(&self, i: usize) -> RECT {
        let w = 82.0f32;
        let gap = 8.0f32;
        let h = 32.0f32;
        let x = self.content_right() - (w * 2.0 + gap);
        let y = self.grid_sub_y() - h * 0.5;
        rect(x + i as f32 * (w + gap), y, w, h)
    }
    /// 网格页视口高度
    pub(crate) fn grid_view_h(&self) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.grid_area_top()).max(0.0)
    }
    // -----------------------------------------------------------------------
    // 详情页（歌手 / 专辑 / 歌单）
    // -----------------------------------------------------------------------
    pub(crate) fn detail_hero(&self) -> RECT {
        rect(self.content_left(), self.view_top() + PAD_TOP,
             self.content_w(), 200.0)
    }
    /// 详情页曲目标题中心 y
    pub(crate) fn detail_section_cy(&self) -> f32 { self.detail_hero().bottom as f32 + 40.0 }
    /// 详情页封面 (x, y, size)
    pub(crate) fn detail_cover(&self) -> (f32, f32, f32) {
        let h = self.detail_hero();
        let cs = 132.0f32;
        (h.left as f32 + 24.0, h.top as f32 + ((h.bottom - h.top) as f32 - cs) * 0.5, cs)
    }
    pub(crate) fn detail_info_x(&self) -> f32 { self.detail_cover().0 + 132.0 + 26.0 }
    /// 详情页「播放全部」按钮
    pub(crate) fn detail_play_btn(&self) -> RECT {
        let h = self.detail_hero();
        rect(self.detail_info_x(), h.top as f32 + 142.0, 116.0, 36.0)
    }
    /// 详情页表头 y
    pub(crate) fn detail_table_top(&self) -> f32 { self.detail_hero().bottom as f32 + 66.0 }
    pub(crate) fn detail_list_top(&self) -> f32 { self.detail_table_top() + 34.0 }
    pub(crate) fn detail_list_h(&self) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.detail_list_top()).max(0.0)
    }
    /// 歌单页头部胶囊
    pub(crate) fn pl_new_btn(&self) -> RECT {
        rect(self.content_right() - 104.0, self.view_top() + PAD_TOP + 22.0, 104.0, 34.0)
    }
    pub(crate) fn pl_play_all_btn(&self) -> RECT {
        rect(self.content_right() - 112.0, self.view_top() + PAD_TOP + 24.0, 112.0, 34.0)
    }
    pub(crate) fn pl_add_btn(&self) -> RECT {
        let p = self.pl_play_all_btn();
        rect(p.left as f32 - 104.0, p.top as f32, 96.0, (p.bottom - p.top) as f32)
    }
    pub(crate) fn pl_rename_btn(&self) -> RECT {
        let a = self.pl_add_btn();
        rect(a.left as f32 - 84.0, a.top as f32, 76.0, (a.bottom - a.top) as f32)
    }
    pub(crate) fn pl_done_btn(&self) -> RECT { self.pl_play_all_btn() }
    pub(crate) fn pl_title_box(&self) -> RECT {
        rect(self.content_left(), self.view_top() + PAD_TOP + 8.0, 320.0, 34.0)
    }
    pub(crate) fn pl_rows_top(&self) -> f32 { self.view_top() + PAD_TOP + self.head_h() }
    pub(crate) fn pl_row_h(&self) -> f32 { CARD_ROW_H }
    pub(crate) fn pl_row(&self, i: usize) -> RECT {
        rect(self.content_left(), self.pl_rows_top() + i as f32 * CARD_ROW_H,
             self.content_w(), CARD_ROW_H)
    }
    pub(crate) fn pl_view_h(&self) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.pl_rows_top()).max(0.0)
    }
    pub(crate) fn pl_max_scroll(&self, n: usize) -> f32 {
        (n as f32 * CARD_ROW_H - self.pl_view_h()).max(0.0)
    }
    pub(crate) fn pl_delete_btn(&self, i: usize) -> RECT {
        let r = self.pl_row(i);
        rect(r.right as f32 - 36.0, r.top as f32 + 18.0, 26.0, 26.0)
    }

    // -----------------------------------------------------------------------
    // 设置页（整窗覆盖：侧栏 220 + 内容）
    // -----------------------------------------------------------------------
    pub(crate) fn settings_side_w(&self) -> f32 {
        (self.w * 0.2).clamp(160.0, 220.0).round()
    }
    pub(crate) fn settings_nav(&self, i: usize) -> RECT {
        rect(14.0, 70.0 + i as f32 * 42.0, self.settings_side_w() - 28.0, 38.0)
    }
    pub(crate) fn settings_close_btn(&self) -> RECT {
        rect(self.w - 54.0, 16.0, 32.0, 32.0)
    }
    pub(crate) fn settings_main_x(&self) -> f32 { self.settings_side_w() + 34.0 }
    pub(crate) fn settings_main_w(&self) -> f32 {
        (self.w - self.settings_side_w() - 68.0).max(200.0)
    }
    /// 设置页内容滚动视口
    pub(crate) fn settings_view(&self) -> RECT {
        rect(self.settings_main_x(), 70.0, self.settings_main_w(), (self.h - 94.0).max(0.0))
    }

    // -----------------------------------------------------------------------
    // 其他弹层
    // -----------------------------------------------------------------------
    pub(crate) fn confirm_card(&self) -> RECT {
        let (w, h) = (420.0f32, 214.0f32);
        rect((self.w - w) * 0.5, (self.h - h) * 0.5, w, h)
    }
    pub(crate) fn confirm_btn(&self, i: usize) -> RECT {
        let c = self.confirm_card();
        let (bw, bh) = if i == 0 { (148.0f32, 36.0f32) } else { (88.0f32, 36.0f32) };
        let right = c.right as f32 - 20.0;
        let x = if i == 0 { right - 88.0 - 10.0 - 148.0 } else { right - 88.0 };
        rect(x, c.bottom as f32 - 20.0 - bh, bw, bh)
    }
    pub(crate) fn confirm_check(&self) -> RECT {
        let c = self.confirm_card();
        rect(c.left as f32 + 20.0, c.bottom as f32 - 20.0 - 36.0 - 34.0, 20.0, 20.0)
    }
    /// 沉浸页返回键（左上）
    pub(crate) fn imm_back_btn(&self) -> RECT { rect(18.0, 16.0, 34.0, 34.0) }
    /// 沉浸页左栏中心 x
    pub(crate) fn imm_left_cx(&self) -> f32 { self.w * 0.25 }
    /// 沉浸页封面：返回 (x, y, size)
    pub(crate) fn imm_cover(&self) -> (f32, f32, f32) {
        let col_w = (self.w * 0.5 - 60.0).max(120.0);
        let cs = (col_w * 0.54).clamp(120.0, 240.0);
        // 左栏纵向：封面 / 标题 / 副标题 / 控制 / 进度
        let stack = cs + 20.0 + 26.0 + 22.0 + 52.0 + 20.0 + 24.0;
        let top = ((self.h - stack) * 0.5).max(64.0);
        (self.imm_left_cx() - cs * 0.5, top, cs)
    }
    pub(crate) fn imm_title_y(&self) -> f32 {
        let (_, y, cs) = self.imm_cover();
        y + cs + 20.0 + 13.0
    }
    pub(crate) fn imm_sub_y(&self) -> f32 { self.imm_title_y() + 24.0 }
    pub(crate) fn imm_ctrl_y(&self) -> f32 { self.imm_sub_y() + 26.0 + 26.0 }
    pub(crate) fn imm_play_c(&self) -> (f32, f32) {
        (self.imm_left_cx(), self.imm_ctrl_y())
    }
    pub(crate) fn imm_prev_c(&self) -> (f32, f32) {
        (self.imm_left_cx() - 66.0, self.imm_ctrl_y())
    }
    pub(crate) fn imm_next_c(&self) -> (f32, f32) {
        (self.imm_left_cx() + 66.0, self.imm_ctrl_y())
    }
    /// 沉浸页进度轨：返回 (x, y, w, h)
    pub(crate) fn imm_progress(&self) -> (f32, f32, f32, f32) {
        let col_w = (self.w * 0.5 - 60.0).max(160.0);
        let total = (col_w * 0.72).min(340.0);
        let w = (total - 80.0).max(80.0);
        let y = self.imm_ctrl_y() + 26.0 + 20.0;
        (self.imm_left_cx() - total * 0.5 + 40.0, y, w, 3.0)
    }
    /// 沉浸页歌词列
    pub(crate) fn imm_lyric_x(&self) -> f32 { self.w * 0.52 }
    pub(crate) fn imm_lyric_w(&self) -> f32 { (self.w * 0.48 - 120.0).max(160.0) }
    /// 多选浮动条
    pub(crate) fn sel_bar(&self) -> RECT {
        let (w, h) = (528.0, 44.0);
        rect(self.main_x + (self.main_w - w) * 0.5, self.bar_y - h - 18.0, w, h)
    }
    pub(crate) fn sel_btn(&self, i: usize) -> RECT {
        let b = self.sel_bar();
        let bw = 96.0;
        let gap = 8.0;
        let x = b.left as f32 + 12.0 + 96.0 + 12.0 + i as f32 * (bw + gap);
        rect(x, b.top as f32 + 7.0, bw, 30.0)
    }
    pub(crate) fn empty_add_btn(&self) -> RECT {
        let mid = self.main_y + self.main_h * 0.5;
        rect(self.main_x + self.main_w * 0.5 - 84.0, mid + 42.0, 168.0, 40.0)
    }
    /// 内容区头部右上：定位键（不是设计稿的主要元素，保留能力）
    pub(crate) fn locate_btn(&self) -> RECT {
        rect(self.content_right() - 38.0, self.main_y + self.main_h - 52.0, 34.0, 34.0)
    }
    // -----------------------------------------------------------------------
    // 面板脏矩形（增量重绘）
    // -----------------------------------------------------------------------
    pub(crate) fn title_panel(&self) -> RECT {
        rect(self.main_x, 0.0, self.main_w, TOPBAR_H)
    }
    pub(crate) fn side_panel(&self) -> RECT {
        rect(0.0, 0.0, self.side_w, self.side_h)
    }
    pub(crate) fn main_panel(&self) -> RECT {
        rect(self.main_x, self.main_y, self.main_w, self.main_h)
    }
    pub(crate) fn bar_panel(&self) -> RECT {
        rect(self.bar_x, self.bar_y - 2.0, self.bar_w, self.bar_h + 2.0)
    }

    /// 右键菜单
    pub(crate) fn ctx_rect(&self, x: f32, y: f32, n: usize) -> RECT {
        let w = CTX_W;
        let h = n as f32 * CTX_ITEM_H + 12.0;
        rect(x.min(self.w - w - 8.0).max(8.0), y.min(self.h - h - 8.0).max(8.0), w, h)
    }
    pub(crate) fn ctx_item(&self, menu: RECT, i: usize) -> RECT {
        rect(menu.left as f32 + 6.0, menu.top as f32 + 6.0 + i as f32 * CTX_ITEM_H,
             (menu.right - menu.left) as f32 - 12.0, CTX_ITEM_H)
    }

    /// 提示卡片
    pub(crate) fn tip_card(&self, cx: f32, anchor_top: f32, w: f32, h: f32) -> RECT {
        let x = (cx - w * 0.5).min(self.w - w - 8.0).max(8.0);
        let y = if anchor_top >= h + 18.0 { anchor_top - h - 10.0 } else { anchor_top + 18.0 };
        rect(x, y.min(self.h - h - 8.0).max(4.0), w, h)
    }
    pub(crate) fn tip_progress_card(&self, pct: f32, w: f32, h: f32) -> RECT {
        let (px, py, pw, ph) = self.progress();
        self.tip_card(px + pw * pct.clamp(0.0, 1.0), py - ph, w, h)
    }
    pub(crate) fn tip_vol_card(&self, w: f32, h: f32) -> RECT {
        let (tx, ty, tw, th) = self.volume(true);
        let cx = tx + tw * 0.5;
        let x = (cx - w * 0.5).min(self.w - w - 8.0).max(8.0);
        let y = (ty + th + 8.0).min(self.h - h - 6.0);
        rect(x, y, w, h)
    }
}

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> RECT {
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

pub(crate) fn rect_hit(r: &RECT, x: f32, y: f32) -> bool {
    x >= r.left as f32 && x < r.right as f32 && y >= r.top as f32 && y < r.bottom as f32
}

// ---------------------------------------------------------------------------
// 过渡垫片：旧模块仍在引用这些锚点，重写完成后删除。
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_geometry_is_consistent() {
        let l = Layout::new(1200.0, 800.0);
        assert_eq!(l.side_w, 240.0);
        assert_eq!(l.main_x, 240.0);
        assert!(l.bar_y + l.bar_h <= 800.0);
        let play = l.play_all_btn();
        assert!(play.left as f32 >= l.main_x);
        assert!(play.right as f32 <= l.main_x + l.main_w);
        // 行高与视口非负
        assert!(l.list_view_h(View::AllSongs) >= 0.0);
    }

    #[test]
    fn columns_stay_inside_content() {
        let l = Layout::new(1200.0, 800.0);
        let (tx, ax, alx, right) = l.cols();
        assert!(tx < ax && ax < alx && alx < right);
        assert!(right <= l.main_x + l.main_w);
    }

    /// 顶栏从窗口顶部开始，不能加 main_y；否则按钮/搜索框会掉到内容区上。
    #[test]
    fn topbar_controls_stay_inside_the_topbar() {
        let l = Layout::new(1200.0, 800.0);
        for i in 0..7 {
            let r = l.topbar_btn(i);
            assert!(r.top >= 0 && r.bottom <= TOPBAR_H as i32, "topbar button {i} out of band");
        }
        let s = l.search_box();
        assert!(s.top >= 0 && s.bottom <= TOPBAR_H as i32, "search box out of topbar");
        assert!(s.left as f32 >= l.main_x);
        // 首页 Hero 必须在问候语下方、歌曲表头在 Hero 下方
        assert!(l.hero_rect().top as f32 > l.home_hello_y());
        assert!(l.home_table_top() > l.hero_rect().bottom as f32);
    }
}
