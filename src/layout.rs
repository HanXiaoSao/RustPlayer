//! 纯几何：全部矩形与锚点都从这里取，绘制与命中读同一份。
//!
//! 布局对齐设计稿：
//! - 侧栏贯穿整窗高度（宽 clamp 180..244，1200 宽时为 244）
//! - 主区顶栏 64、播放栏 104、内容区自适应
//! - 列表行高：歌曲 54、队列 60、卡片列表 62
//! - 内容区左右留白 28、顶 26
use winapi::shared::windef::RECT;
use std::sync::atomic::{AtomicU8, Ordering};
use crate::state::View;

// ---------------------------------------------------------------------------
// 界面密度（设置页可切换）：紧凑 / 标准 / 宽松
// ---------------------------------------------------------------------------
static DENSITY: AtomicU8 = AtomicU8::new(1);

pub(crate) fn set_density(d: u8) { DENSITY.store(d.min(2), Ordering::Relaxed); }
pub(crate) fn density() -> u8 { DENSITY.load(Ordering::Relaxed) }
/// 歌曲行高
pub(crate) fn list_row_h() -> f32 { match density() { 0 => 46.0, 2 => 64.0, _ => 54.0 } }
/// 队列行高
pub(crate) fn queue_row_h() -> f32 { match density() { 0 => 52.0, 2 => 68.0, _ => 60.0 } }
/// 卡片列表行高（歌手/专辑/歌单）
pub(crate) fn card_row_h() -> f32 { match density() { 0 => 54.0, 2 => 72.0, _ => 62.0 } }

// ---------------------------------------------------------------------------
// 尺寸常量
// ---------------------------------------------------------------------------
/// 顶栏高度
pub(crate) const TOPBAR_H: f32 = 64.0;
/// 播放栏高度
pub(crate) const BAR_H: f32 = 104.0;
/// 表头高度（设计稿 `.thead / .queue-head{height:32px}`）
pub(crate) const THEAD_H: f32 = 32.0;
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
/// 表格行内边距（设计稿 `.thead,.trow{padding:0 10px}`）
pub(crate) const COL_PAD: f32 = 10.0;
/// 表格列间距（设计稿 `gap:12px`）
pub(crate) const COL_GAP: f32 = 12.0;
/// 侧栏
pub(crate) const SIDE_MAX: f32 = 244.0;
pub(crate) const SIDE_MIN: f32 = 180.0;

/// 顶栏高度别名：`render::mod::bg_fill` 按整窗铺标题带时用这个名字。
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
            row_h: list_row_h(),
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
        // 设计稿 `.side{padding:22px 14px}` + `.brand{padding:0 10px 22px}` → 左 24
        rect(self.side_x + 24.0, self.side_y + 22.0, self.side_w - 38.0, 34.0)
    }
    /// 导航项：侧栏 padding-top 22 + brand 56 + navgroup(14+13+8) ≈ 113；行高 36
    pub(crate) fn nav_rect(&self, i: usize) -> RECT {
        rect(self.side_x + 14.0, self.side_y + 113.0 + i as f32 * 36.0,
             self.side_w - 28.0, 36.0)
    }
    /// 侧栏歌单折叠标题（发现 4 项之后）
    pub(crate) fn playlist_head_rect(&self) -> RECT {
        // 4 个 nav 结束于 113+144=257；fold-head margin-top 10、高 26
        rect(self.side_x + 14.0, self.side_y + 113.0 + 36.0 * 4.0 + 10.0,
             self.side_w - 28.0, 26.0)
    }
    /// 侧栏歌单行（`.pl` 高 34、折叠头 margin-bottom 4）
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
        // 折叠头 bottom + 4 + 行高 + pl-list margin-bottom 8 + fold-head margin-top 10
        let y = self.playlist_head_rect().bottom as f32 + 4.0 + rows as f32 * 34.0 + 18.0;
        rect(self.side_x + 14.0, y, self.side_w - 28.0, 26.0)
    }
    /// 文件夹行（`.pl` 高 34）
    pub(crate) fn folder_row_at(&self, head: RECT, i: usize) -> RECT {
        let y = head.bottom as f32 + 4.0 + i as f32 * 34.0;
        rect(self.side_x + 14.0, y, self.side_w - 28.0, 34.0)
    }
    pub(crate) fn folder_rows_capacity_at(&self, head: RECT) -> usize {
        let top = head.bottom as f32 + 4.0;
        let bottom = self.side_y + self.side_h - 16.0;
        (((bottom - top) / 34.0).floor().max(0.0)) as usize
    }

    // -----------------------------------------------------------------------
    // 顶栏（主区）
    // -----------------------------------------------------------------------
    /// 顶栏按钮：0 返回 / 1 前进（左），2 主题 / 3 设置 / 4 最小化 / 5 最大化 / 6 关闭（右）
    ///
    /// 设计稿 `.topbar{padding:0 28px;gap:12px}` + `.rnd{30x30}`：
    /// 返回 28–58、前进 70–100。`.top-right{gap:4px}` + `.winsep{margin:0 6px}` 表示
    /// 设置与最小化之间是 `4 + 1 + 4 + 6 + 6 = 21`，不是 14。
    pub(crate) fn topbar_btn(&self, i: usize) -> RECT {
        let size = 30.0;
        let y = (TOPBAR_H - size) * 0.5;
        if i < 2 {
            return rect(self.main_x + 28.0 + i as f32 * (size + 12.0), y, size, size);
        }
        // 右侧 5 键：主题 / 设置 |(21px)| 最小化 / 最大化 / 关闭
        let sep = 21.0;
        let total = 5.0 * size + 4.0 * 4.0 + (sep - 4.0);
        let x0 = self.main_x + self.main_w - 28.0 - total;
        let k = i - 2;
        let mut x = x0;
        for j in 0..k {
            x += size + if j == 1 { sep } else { 4.0 };
        }
        rect(x, y, size, size)
    }
    /// 搜索框：主区左侧两个导航键之后，居中可伸缩（高度 34）
    ///
    /// 设计稿 `.search{flex:0 1 300px;margin-left:6px}`：左缘 = 前进键右缘 100 + 12(gap) + 6 = 118。
    pub(crate) fn search_box(&self) -> RECT {
        let left = self.main_x + 28.0 + 30.0 + 12.0 + 30.0 + 12.0 + 6.0;
        let right_limit = self.topbar_btn(2).left as f32 - 12.0;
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
    pub(crate) fn table_top(&self, view: View) -> f32 {
        if view == View::Queue {
            return self.queue_table_top();
        }
        self.view_top() + PAD_TOP + self.head_h()
    }
    /// 表头下方行起点（表头 32 高）
    pub(crate) fn list_top(&self, view: View) -> f32 { self.table_top(view) + THEAD_H }
    /// 列表视口高度
    pub(crate) fn list_view_h(&self, view: View) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.list_top(view)).max(0.0)
    }
    /// 页头「播放全部」按钮（右侧）
    pub(crate) fn play_all_btn(&self) -> RECT {
        rect(self.content_right() - 112.0, self.view_top() + PAD_TOP + 24.0, 112.0, 34.0)
    }
    /// 表格列：序号 + 歌曲 + 歌手 + 专辑 + 时长。
    ///
    /// 严格按设计稿 `grid-template-columns:36px 2fr 1fr 1fr 50px; gap:12px;
    /// padding:0 10px` 推导：可伸缩列平分剩余宽度，与窗口宽度无关地保持
    /// 「歌曲 : 歌手 : 专辑 = 2 : 1 : 1」。百分比 + clamp 的旧算法会让窄窗下
    /// 歌手列被挤到歌名上，也会让时长列和行底右端错位。
    ///
    /// 返回 `(歌曲列起点 = 行封面 x, 歌手列 x, 专辑列 x, 时长右缘)`。
    pub(crate) fn cols(&self) -> (f32, f32, f32, f32) {
        let inner = (self.content_w() - COL_PAD * 2.0).max(220.0);
        let flex = (inner - COL_IDX - COL_DUR - COL_GAP * 4.0).max(150.0);
        let wide = flex * 0.5;      // 2fr
        let narrow = flex * 0.25;   // 1fr
        let tx = self.content_left() + COL_PAD + COL_IDX + COL_GAP;
        let ax = tx + wide + COL_GAP;
        let alx = ax + narrow + COL_GAP;
        (tx, ax, alx, self.content_right() - COL_PAD)
    }
    /// 首页 Hero 卡
    pub(crate) fn hero_rect(&self) -> RECT {
        let top = self.view_top() + PAD_TOP + 50.0;
        rect(self.content_left(), top, self.content_w(), 184.0)
    }
    /// Hero 卡内部几何��设计稿 `.hero{padding:0 30px}`、`.hero-cover{132x132}`。
    ///
    /// `scroll` 是首页整页滚动偏移：Hero 内部所有元素都随它平移，
    /// 绘制与命中必须用同一个值，否则滚动后点按钮会点空。
    pub(crate) fn hero_inner(&self, scroll: f32) -> HeroGeom {
        let h = self.hero_rect();
        let x = h.left as f32;
        let y = h.top as f32 - scroll;
        let w = (h.right - h.left) as f32;
        let hh = (h.bottom - h.top) as f32;
        let pad = 30.0;
        // 封面贴右缘内 pad；文字区在它左边留 20（设计稿 `gap:20px`）
        let cover = 132.0;
        HeroGeom {
            x,
            y,
            w,
            h: hh,
            pad,
            cover,
            cover_x: x + w - cover - pad,
            cover_y: y + (hh - cover) * 0.5,
            text_w: (w - pad * 2.0 - cover - 20.0).max(120.0),
        }
    }
    /// 首页问候语中心 y
    pub(crate) fn home_hello_y(&self) -> f32 { self.view_top() + PAD_TOP + 17.0 }
    /// 首页「全部歌曲」标题中心 y（设计稿 `.sectionhead margin:30px 0 14px`）
    pub(crate) fn home_section_cy(&self) -> f32 { self.hero_rect().bottom as f32 + 41.0 }
    /// 首页歌曲表头 y（Hero 之下）
    pub(crate) fn home_table_top(&self) -> f32 {
        self.hero_rect().bottom as f32 + 66.0
    }
    /// 首页歌曲行起点（表头之下）
    pub(crate) fn home_list_top(&self) -> f32 { self.home_table_top() + THEAD_H }

    /// Hero 两个按钮的矩形：`i` = 0 播放/暂停、1 查看专辑。
    ///
    /// 宽度按设计稿 `padding:0 16px` + 图标 14 + `gap:7` + 文字实测（`playing`
    /// 会改变第一个按钮的文案，进而改变宽度）。绘制与命中调用同一个函数，
    /// 内部只用 `measure_w`，两条路径都不需要 HDC。
    pub(crate) fn hero_btn(&self, i: usize, scroll: f32, playing: bool) -> RECT {
        let g = self.hero_inner(scroll);
        let play_txt = if playing { "暂停" } else { "播放" };
        let x0 = g.x + g.pad;
        if i == 0 {
            rect(x0, g.y + 126.0, hero_btn_w(play_txt), 34.0)
        } else {
            rect(x0 + hero_btn_w(play_txt) + 10.0, g.y + 126.0,
                 hero_btn_w("查看专辑"), 34.0)
        }
    }
    /// 首页整页滚动上限：问候 + Hero + 标题 + 表头 + 行 + 底部留白
    pub(crate) fn home_max_scroll(&self, rows: usize) -> f32 {
        let content_h = (self.home_list_top() - self.view_top())
            + rows as f32 * list_row_h() + 40.0;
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
    /// 播放栏左右内边距：`clamp(14px, 2.5vw, 30px)`（设计稿 `.playbar padding`）
    pub(crate) fn bar_pad(&self) -> f32 { (self.w * 0.025).clamp(14.0, 30.0).round() }
    /// 播放栏三栏列间距：`clamp(12px, 2vw, 28px)`
    pub(crate) fn bar_gap(&self) -> f32 { (self.w * 0.02).clamp(12.0, 28.0).round() }
    /// 三栏 `1fr / 1.4fr / 1fr` 的列宽
    fn bar_col(&self, weight: f32) -> f32 {
        let avail = (self.bar_w - self.bar_pad() * 2.0 - self.bar_gap() * 2.0).max(240.0);
        avail * weight / 3.4
    }
    /// 左区封面 (x, y, size)
    pub(crate) fn bar_cover(&self) -> (f32, f32, f32) {
        let cs = 60.0;
        (self.bar_x + self.bar_pad(), self.bar_y + (self.bar_h - cs) * 0.5, cs)
    }
    pub(crate) fn bar_text_x(&self) -> f32 {
        let (cx, _, cs) = self.bar_cover();
        cx + cs + 14.0
    }
    pub(crate) fn bar_text_right(&self) -> f32 {
        self.bar_x + self.bar_pad() + self.bar_col(1.0)
    }
    pub(crate) fn bar_title_y(&self) -> f32 { self.bar_ctrl_y() - 11.0 }
    pub(crate) fn bar_sub_y(&self) -> f32 { self.bar_ctrl_y() + 9.5 }

    /// 传输组中心 x
    pub(crate) fn transport_cx(&self) -> f32 { self.bar_x + self.bar_w * 0.5 }
    /// 播放钮中心。
    ///
    /// 设计稿 `.ctr` 是 `flex-direction:column`（按钮行 + 进度行），
    /// 竖向按 `gap:9px` 排：按钮行 46 高、进度行 3 高，整组 58，
    /// 居中后按钮行中心 = bar 中心 - 6。
    pub(crate) fn play_c(&self) -> (f32, f32) {
        (self.transport_cx(), self.bar_ctrl_y() - 6.0)
    }
    /// 设计稿 `.ctr .buttons{gap:24px}`：32/46/32 宽 → 中心距 23+24+16 = 63
    pub(crate) fn prev_c(&self) -> (f32, f32) { (self.play_c().0 - 63.0, self.play_c().1) }
    pub(crate) fn next_c(&self) -> (f32, f32) { (self.play_c().0 + 63.0, self.play_c().1) }
    /// 模式键在传输组最左
    pub(crate) fn mode_c(&self) -> (f32, f32) { (self.play_c().0 - 126.0, self.play_c().1) }

    /// 进度条（播放钮下方）：返回 (x, y, w, h)
    ///
    /// 设计稿 `.pg-line{max-width:520px;gap:12px}`，宽度撑满中栏（1.4fr），
    /// 两侧时间各 34 宽。这里返回的是**轨道**矩形，时间锚点见 `progress_time_x`。
    pub(crate) fn progress(&self) -> (f32, f32, f32, f32) {
        let total = self.bar_col(1.4).clamp(180.0, 520.0);
        // 轨道两侧各让出 34（时间）+ 12（gap）
        let w = (total - 2.0 * (34.0 + 12.0)).max(120.0);
        let x = self.transport_cx() - total * 0.5 + 34.0 + 12.0;
        let y = self.play_c().1 + 23.0 + 9.0 + 1.5;
        (x, y, w, 3.0)
    }
    /// 进度条两侧时间码的锚点：`(left_right_align_x, right_center_x)`。
    pub(crate) fn progress_time_x(&self) -> (f32, f32) {
        let (px, _, pw, _) = self.progress();
        (px - 12.0, px + pw + 12.0 + 17.0)
    }
    pub(crate) fn bar_right(&self) -> f32 { self.bar_x + self.bar_w }
    /// 右下角：展开（沉浸）键（右内边距 30 + 半按钮 15）
    pub(crate) fn expand_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - self.bar_pad() - 15.0, self.bar_ctrl_y())
    }
    /// 播放队列键（gap 12）
    pub(crate) fn list_btn_c(&self) -> (f32, f32) {
        let (ex, ey) = self.expand_btn_c();
        (ex - 15.0 - 12.0 - 15.0, ey)
    }
    /// 音量轨：返回 (x, y, w, h)（队列键左 gap 12 + 按钮 30 + gap 12）
    pub(crate) fn volume(&self, _open: bool) -> (f32, f32, f32, f32) {
        let w = 96.0;
        let (lx, ly) = self.list_btn_c();
        let x = lx - 15.0 - 12.0 - w;
        (x, ly - 1.5, w, 3.0)
    }
    /// 喇叭键（音量轨左 gap 12 + 半按钮 15）
    pub(crate) fn vol_btn_c(&self) -> (f32, f32) {
        let (tx, ty, _, _) = self.volume(true);
        (tx - 12.0 - 15.0, ty + 1.5)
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
    /// 队列整页的列：`26 / 30 / 38 / 2fr / 1fr / 50 / 26`、`gap:12`、`padding:0 12`
    /// （设计稿 `.queue-head,.queue-row`）。
    ///
    /// 返回 `(drag_cx, num_cx, thumb_x, info_x, album_x, dur_right, rm_cx)`。
    /// 绘制与命中都从这里取，不再手算 `x + w*0.62`。
    pub(crate) fn queue_cols(&self) -> QueueCols {
        let left = self.content_left();
        let pad = 12.0;
        let gap = 12.0;
        let (drag, num, thumb, dur, rm) = (26.0, 30.0, 38.0, 50.0, 26.0);
        let inner = (self.content_w() - pad * 2.0).max(260.0);
        let flex = (inner - drag - num - thumb - dur - rm - gap * 6.0).max(120.0);
        let info_w = flex * 2.0 / 3.0;
        let album_w = flex / 3.0;
        let drag_cx = left + pad + drag * 0.5;
        let num_cx = drag_cx + drag * 0.5 + gap + num * 0.5;
        let thumb_x = left + pad + drag + gap + num + gap;
        let info_x = thumb_x + thumb + gap;
        let album_x = info_x + info_w + gap;
        let dur_right = album_x + album_w + gap + dur;
        let rm_cx = dur_right + gap + rm * 0.5;
        QueueCols { drag_cx, num_cx, thumb_x, info_x, info_w, album_x, album_w, dur_right, rm_cx }
    }
    pub(crate) fn queue_list_h(&self) -> f32 {
        let r = self.queue_rect();
        ((r.bottom - r.top) as f32 - self.queue_header_h() - 8.0).max(0.0)
    }
    pub(crate) fn queue_save_btn(&self) -> RECT { self.queue_page_save_btn() }
    pub(crate) fn queue_close_btn(&self) -> RECT {
        // 设计稿 `.qp-head` padding 14px 16px + `.x` 26×26
        let r = self.queue_rect();
        rect(r.right as f32 - 16.0 - 26.0, r.top as f32 + 14.0, 26.0, 26.0)
    }
    /// 队列页标题 / 引导 / 小标题 / 表格头（设计稿 `.view-title + .view-lead + .subhead`）
    pub(crate) fn queue_title_y(&self) -> f32 { self.view_top() + PAD_TOP + 17.0 }
    pub(crate) fn queue_lead_y(&self) -> f32 { self.queue_title_y() + 30.0 }
    pub(crate) fn queue_sub_y(&self) -> f32 { self.queue_lead_y() + 26.0 }
    pub(crate) fn queue_table_top(&self) -> f32 { self.queue_sub_y() + 22.0 }
    /// 队列页「保存为歌单」工具胶囊（右上，与 subhead 垂直居中）
    pub(crate) fn queue_page_save_btn(&self) -> RECT {
        rect(self.content_right() - 112.0, self.queue_sub_y() - 15.0, 112.0, 30.0)
    }
    /// 队列页「清空」工具胶囊
    pub(crate) fn queue_page_clear_btn(&self) -> RECT {
        let r = self.queue_page_save_btn();
        rect(r.left as f32 - 8.0 - 72.0, r.top as f32, 72.0, 30.0)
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
    pub(crate) fn grid_sub_y(&self) -> f32 { self.grid_lead_y() + 40.0 }
    /// 网格 / 列表内容起点（筛选行之下）
    pub(crate) fn grid_area_top(&self) -> f32 { self.grid_sub_y() + 66.0 }
    /// 网格页筛选胶囊：全部 / 无损 / 有封面
    pub(crate) fn grid_filter_btn(&self, i: usize) -> RECT {
        rect(self.content_left() + i as f32 * 74.0, self.grid_sub_y() + 26.0, 68.0, 28.0)
    }
    /// 网格页工具按钮（0 网格 / 1 列表）：高 30 胶囊、间距 8
    pub(crate) fn grid_tool_btn(&self, i: usize) -> RECT {
        let w = 74.0f32;
        let gap = 8.0f32;
        let h = 30.0f32;
        let x = self.content_right() - (w * 2.0 + gap);
        let y = self.grid_sub_y() - h * 0.5;
        rect(x + i as f32 * (w + gap), y, w, h)
    }
    /// 网格页视口高度
    pub(crate) fn grid_view_h(&self) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.grid_area_top()).max(0.0)
    }
    /// 网格单元宽度：`grid-template-columns:repeat(auto-fill,minmax(min_w,1fr))`、
    /// 列间距 16（设计稿 `gap:20px 16px`）。
    pub(crate) fn grid_cell_w(&self, cols: usize) -> f32 {
        (self.content_w() - 16.0 * (cols.max(1) as f32 - 1.0)) / cols.max(1) as f32
    }
    /// 网格单元高度。
    ///
    /// 设计稿两张卡的内边距不同，高度不能共用一个常数：
    /// - 歌手卡 `padding:14px 10px` + 圆形头像（宽 = cell - 20）+ `margin-bottom:12px`
    ///   + 名字 13/600 + `margin-top:4px` 的曲目数 11/400
    /// - 专辑卡 `padding:8px` + 方形封面（宽 = cell - 16）+ `margin-top:10px`
    ///   + 名字 12/600 + `margin-top:3px` 的歌手 11/400
    ///
    /// 行间距 20 由调用方的 `cell_h + 20` 承担，这里只返回单元自身高度。
    pub(crate) fn grid_cell_h(&self, cols: usize, artists: bool) -> f32 {
        let cw = self.grid_cell_w(cols);
        if artists {
            14.0 + (cw - 20.0) + 12.0 + 18.0 + 4.0 + 15.0 + 14.0
        } else {
            8.0 + (cw - 16.0) + 10.0 + 17.0 + 3.0 + 15.0 + 8.0
        }
    }
    /// 网格单元的屏幕矩形。`scroll` 是网格页滚动偏移。
    pub(crate) fn grid_cell(&self, i: usize, cols: usize, scroll: f32, artists: bool) -> RECT {
        let cols = cols.max(1);
        let cw = self.grid_cell_w(cols);
        let ch = self.grid_cell_h(cols, artists);
        let row = i / cols;
        let col = i % cols;
        rect(self.content_left() + col as f32 * (cw + 16.0),
             self.grid_area_top() + row as f32 * (ch + 20.0) - scroll,
             cw, ch)
    }
    /// 网格页内容总高度（滚动上限的唯一来源：绘制、命中、滚轮都调它）。
    pub(crate) fn grid_content_h(&self, count: usize, artists: bool, grid: bool) -> f32 {
        if !grid { return count as f32 * card_row_h(); }
        let cols = self.grid_cols(if artists { 130.0 } else { 150.0 });
        count.div_ceil(cols) as f32 * (self.grid_cell_h(cols, artists) + 20.0)
    }
    /// 网格卡片上的 hover 播放角标。
    ///
    /// 设计稿：歌手 `right:6px;bottom:6px;36x36`（相对**头像**），
    /// 专辑 `right:10px;bottom:10px;38x38`（相对**封面**）。
    pub(crate) fn grid_badge(&self, cell: RECT, artists: bool) -> RECT {
        let cw = (cell.right - cell.left) as f32;
        if artists {
            // 头像：cell 内缩 10，方形 → 右/下内缩 6
            let ava_x = cell.left as f32 + 10.0;
            let ava_y = cell.top as f32 + 14.0;
            let ava = cw - 20.0;
            rect(ava_x + ava - 6.0 - 36.0, ava_y + ava - 6.0 - 36.0, 36.0, 36.0)
        } else {
            // 封面：cell 内缩 8，方形 → 右/下内缩 10
            let art_x = cell.left as f32 + 8.0;
            let art_y = cell.top as f32 + 8.0;
            let art = cw - 16.0;
            rect(art_x + art - 10.0 - 38.0, art_y + art - 10.0 - 38.0, 38.0, 38.0)
        }
    }
    // -----------------------------------------------------------------------
    // 详情页（歌手 / 专辑 / 歌单）
    // -----------------------------------------------------------------------
    pub(crate) fn detail_hero(&self) -> RECT {
        // 设计稿 `min-height:200px; height:clamp(180px,26vh,236px)`
        let h = (self.h * 0.26).clamp(200.0, 236.0);
        rect(self.content_left(), self.view_top() + PAD_TOP, self.content_w(), h)
    }
    /// 详情页曲目标题中心 y
    pub(crate) fn detail_section_cy(&self) -> f32 { self.detail_hero().bottom as f32 + 40.0 }
    /// 详情页封面 (x, y, size)。
    ///
    /// 设计稿 `.detail-cover{width:clamp(110px,18vw,176px)}`：1200 宽时为 176。
    /// 内边距 `clamp(16px,3vw,26px)` → 1200 宽时为 26（与 `.detail-hero padding` 一致）。
    pub(crate) fn detail_cover(&self) -> (f32, f32, f32) {
        let h = self.detail_hero();
        let cs = (self.w * 0.18).clamp(110.0, 176.0).round();
        let pad = (self.w * 0.03).clamp(16.0, 26.0).round();
        (h.left as f32 + pad, h.top as f32 + ((h.bottom - h.top) as f32 - cs) * 0.5, cs)
    }
    /// 信息列起点：封面右缘 + `gap:26px`（设计稿 `.detail-hero{gap:26px}`）
    pub(crate) fn detail_info_x(&self) -> f32 {
        let (cx, _, cs) = self.detail_cover();
        cx + cs + 26.0
    }
    /// 详情页信息列的文字锚点 `(kind_cy, title_top, stat_cy)`。
    ///
    /// 设计稿 `.detail-hero{align-items:flex-end}` + `.detail-info{padding-bottom:6px}`，
    /// 信息块**贴着 Banner 底部**堆叠：kind → h1（`margin:8px 0 10px`）→ stat
    /// → play-row（`margin-top:18px`）。旧实现把这些 y 写死在 `hy + 46/62/122`，
    /// Banner 一改高度或封面一改尺寸就全错位。
    pub(crate) fn detail_text_anchors(&self) -> (f32, f32, f32) {
        let h = self.detail_hero();
        let pad = (self.w * 0.03).clamp(16.0, 26.0).round();
        let btn = self.detail_btn(0);
        // stat：按钮上方 18（play-row margin-top）+ 自身半高 8
        let stat_cy = btn.top as f32 - 18.0 - 8.0;
        // h1：stat 上方 10（h1 margin-bottom）后，再往上 1 行（34px，line-height 1.1 ≈ 37）
        let title_top = stat_cy - 8.0 - 10.0 - 37.0;
        // kind：h1 上方 8（h1 margin-top）+ 自身半高 6
        let kind_cy = title_top - 8.0 - 6.0;
        let _ = (h, pad);
        (kind_cy, title_top, stat_cy)
    }
    /// 详情页按钮：`i` = 0 播放全部 / 1 加入歌单。
    ///
    /// 设计稿 `.dbtn{height:38px;padding:0 20px;font-size:12px;gap:8px}`，
    /// `.play-row{margin-top:18px}`；按钮宽度按文字实测（两个按钮文案不同）。
    pub(crate) fn detail_btn(&self, i: usize) -> RECT {
        let h = self.detail_hero();
        let hh = (h.bottom - h.top) as f32;
        // 设计稿 `.detail-info{padding-bottom:6px}` + `.play-row{margin-top:18px}`
        let y = h.top as f32 + hh - (self.w * 0.03).clamp(16.0, 26.0).round() - 6.0 - 38.0;
        let w0 = detail_btn_w("播放全部");
        let x = if i == 0 { self.detail_info_x() } else { self.detail_info_x() + w0 + 10.0 };
        let w = if i == 0 { w0 } else { detail_btn_w("加入歌单") };
        rect(x, y, w, 38.0)
    }
    /// 详情页表头 y（Banner margin-bottom 28 + 标题 22 + margin-bottom 12）
    pub(crate) fn detail_table_top(&self) -> f32 { self.detail_hero().bottom as f32 + 62.0 }
    pub(crate) fn detail_list_top(&self) -> f32 { self.detail_table_top() + THEAD_H }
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
    /// 歌单详情页「随机播放」
    pub(crate) fn pl_shuffle_btn(&self) -> RECT {
        let p = self.pl_play_all_btn();
        rect(p.left as f32 - 8.0 - 96.0, p.top as f32, 96.0, (p.bottom - p.top) as f32)
    }
    pub(crate) fn pl_add_btn(&self) -> RECT {
        let s = self.pl_shuffle_btn();
        rect(s.left as f32 - 8.0 - 96.0, s.top as f32, 96.0, (s.bottom - s.top) as f32)
    }
    pub(crate) fn pl_rename_btn(&self) -> RECT {
        let a = self.pl_add_btn();
        rect(a.left as f32 - 8.0 - 76.0, a.top as f32, 76.0, (a.bottom - a.top) as f32)
    }
    pub(crate) fn pl_done_btn(&self) -> RECT { self.pl_play_all_btn() }
    pub(crate) fn pl_title_box(&self) -> RECT {
        rect(self.content_left(), self.view_top() + PAD_TOP, 320.0, 34.0)
    }
    /// 歌单详情页筛选输入框（与标题按钮行对齐，位于按钮组左侧）
    pub(crate) fn pl_filter_box(&self) -> RECT {
        let r = self.pl_rename_btn();
        rect(r.left as f32 - 8.0 - 200.0, r.top as f32 + 2.0, 200.0, 30.0)
    }
    pub(crate) fn pl_rows_top(&self) -> f32 { self.view_top() + PAD_TOP + self.head_h() }
    pub(crate) fn pl_row_h(&self) -> f32 { card_row_h() }
    pub(crate) fn pl_row(&self, i: usize) -> RECT {
        let rh = self.pl_row_h();
        rect(self.content_left(), self.pl_rows_top() + i as f32 * rh,
             self.content_w(), rh)
    }
    pub(crate) fn pl_view_h(&self) -> f32 {
        (self.main_y + self.main_h - 12.0 - self.pl_rows_top()).max(0.0)
    }
    pub(crate) fn pl_max_scroll(&self, n: usize) -> f32 {
        (n as f32 * self.pl_row_h() - self.pl_view_h()).max(0.0)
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
    pub(crate) fn settings_pad_top(&self) -> f32 { (self.w * 0.03).clamp(20.0, 34.0).round() }
    pub(crate) fn settings_nav(&self, i: usize) -> RECT {
        // 设计稿 `.set-side{padding:26px 14px}`、`.set-nav{height:38;margin-bottom:4}`：
        // 标题 18/700 `padding:0 12px 22px` 占 26 + 18 + 22 = 66 之后开始
        rect(14.0, 70.0 + i as f32 * 42.0, self.settings_side_w() - 28.0, 38.0)
    }
    pub(crate) fn settings_close_btn(&self) -> RECT {
        // 设计稿 `.set-close{right:22px;top:22px;32x32}`
        rect(self.w - 22.0 - 32.0, 22.0, 32.0, 32.0)
    }
    /// 内容区左缘：设计稿 `.set-main{padding: … clamp(18px,3.5vw,40px)}`，1200 宽下 40
    pub(crate) fn settings_main_x(&self) -> f32 {
        self.settings_side_w() + (self.w * 0.035).clamp(18.0, 40.0).round()
    }
    pub(crate) fn settings_main_w(&self) -> f32 {
        let pad = (self.w * 0.035).clamp(18.0, 40.0).round();
        (self.w - self.settings_side_w() - pad * 2.0).max(200.0)
    }
    /// 设置卡片宽度：`min(可用宽度, max-width:760)`。
    /// 所有设置卡片的绘制与内部控件几何都必须用它，不能再用 `settings_main_w`。
    pub(crate) fn settings_card_w(&self) -> f32 {
        self.settings_main_w().min(self.settings_panel_max_w())
    }
    /// 设置卡片最大宽度（设计稿 `.panel{max-width:760px}`）
    pub(crate) const fn settings_panel_max_w(&self) -> f32 { 760.0 }
    /// 设置页内容滚动视口（设计稿 `.set-main padding: clamp(20,3vw,34) ... 48`）
    pub(crate) fn settings_view(&self) -> RECT {
        let top = self.settings_pad_top();
        rect(self.settings_main_x(), top, self.settings_main_w(),
             (self.h - top - 48.0).max(0.0))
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
    /// 沉浸页歌词显示模式按钮（右上：34×34 圆形图标键）
    pub(crate) fn imm_lyric_mode_btn(&self) -> RECT { rect(self.w - 18.0 - 34.0, 16.0, 34.0, 34.0) }
    /// 歌词显示模式下拉菜单（贴右上图标键下方、右对齐）
    pub(crate) fn imm_lyric_menu(&self) -> RECT {
        let b = self.imm_lyric_mode_btn();
        let w = 104.0;
        let h = 6.0 * 2.0 + 3.0 * 34.0;
        rect(b.right as f32 - w, b.bottom as f32 + 8.0, w, h)
    }
    /// 下拉菜单第 i 项（0 原文 / 1 双语 / 2 翻译）
    pub(crate) fn imm_lyric_menu_item(&self, i: usize) -> RECT {
        let m = self.imm_lyric_menu();
        rect(m.left as f32 + 6.0, m.top as f32 + 6.0 + i as f32 * 34.0,
             (m.right - m.left) as f32 - 12.0, 34.0)
    }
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
    /// 沉浸页进度轨：返回 (x, y, w, h)，播放键下方 gap 20 + 2
    pub(crate) fn imm_progress(&self) -> (f32, f32, f32, f32) {
        let col_w = (self.w * 0.5 - 60.0).max(160.0);
        let total = (col_w * 0.72).min(340.0);
        let w = (total - 80.0).max(80.0);
        let y = self.imm_ctrl_y() + 26.0 + 22.0;
        (self.imm_left_cx() - total * 0.5 + 40.0, y, w, 3.0)
    }
    /// 沉浸页歌词列（右栏 padding 40px 12% 40px 4%：宽 = 半屏 - 4% - 12%）
    pub(crate) fn imm_lyric_x(&self) -> f32 { self.w * 0.52 }
    pub(crate) fn imm_lyric_w(&self) -> f32 { self.w * 0.42 }
    /// 沉浸页歌词区顶部：比封面顶略高一些（140）
    pub(crate) fn imm_lyric_top(&self) -> f32 { 140.0_f32.min(self.h * 0.35).max(30.0) }
    /// 沉浸页歌词区底部：原本贴底 30，再往上收 50
    pub(crate) fn imm_lyric_bottom(&self) -> f32 { (self.h - 80.0).max(self.imm_lyric_top() + 52.0) }
    /// 当前句所在中线（歌词列垂直中心）
    pub(crate) fn imm_lyric_mid(&self) -> f32 { (self.imm_lyric_top() + self.imm_lyric_bottom()) * 0.5 }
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

    /// Toast / OSD 轻提示卡片：水平居中、贴在底栏上方。
    pub(crate) fn toast_card(&self, w: f32, h: f32) -> RECT {
        let y = (self.bar_y - h - 18.0).max(12.0);
        rect((self.w - w) * 0.5, y, w, h)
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

/// 首页 Hero 的内部几何。所有字段都由 `Layout::hero_inner` 一次算出，
/// 绘制与命中都从这里取，禁止另外算一遍。
pub(crate) struct HeroGeom {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) pad: f32,
    pub(crate) cover: f32,
    pub(crate) cover_x: f32,
    pub(crate) cover_y: f32,
    pub(crate) text_w: f32,
}

/// 队列整页的列锚点，由 `Layout::queue_cols` 一次算出。
pub(crate) struct QueueCols {
    pub(crate) drag_cx: f32,
    pub(crate) num_cx: f32,
    pub(crate) thumb_x: f32,
    pub(crate) info_x: f32,
    pub(crate) info_w: f32,
    pub(crate) album_x: f32,
    pub(crate) album_w: f32,
    pub(crate) dur_right: f32,
    pub(crate) rm_cx: f32,
}

/// Hero 按钮宽度：设计稿 `padding:0 16px` + 图标 14 + `gap:7px`。
/// 文字宽度必须实测，否则「播放」和「查看专辑」共用一个宽度必然有一个偏。
pub(crate) fn hero_btn_w(text: &str) -> f32 {
    let tw = crate::render::gfx::measure_w(text, crate::theme::scale::F_SM,
                                          crate::theme::scale::W_BOLD);
    (16.0 + 14.0 + 7.0 + tw + 16.0).max(72.0)
}

/// 详情页按钮宽度：设计稿 `padding:0 20px` + 图标 16 + `gap:8px` + 12px 文字。
pub(crate) fn detail_btn_w(text: &str) -> f32 {
    let tw = crate::render::gfx::measure_w(text, crate::theme::scale::F_SM,
                                          crate::theme::scale::W_BOLD);
    (20.0 + 16.0 + 8.0 + tw + 20.0).max(84.0)
}

pub(crate) fn rect_hit(r: &RECT, x: f32, y: f32) -> bool {
    x >= r.left as f32 && x < r.right as f32 && y >= r.top as f32 && y < r.bottom as f32
}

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

    /// 设计稿 `grid-template-columns:36px 2fr 1fr 1fr 50px`：
    /// 歌曲列应是歌手/专辑列的两倍宽，且三列比不随窗宽变化。
    #[test]
    fn song_columns_keep_the_design_two_one_one_ratio() {
        for w in [820.0, 1200.0, 1600.0] {
            let l = Layout::new(w, 800.0);
            let (tx, ax, alx, right) = l.cols();
            let title = ax - COL_GAP - tx;
            let artist = alx - COL_GAP - ax;
            let album = (right - COL_DUR - COL_GAP) - alx;
            assert!((title / artist - 2.0).abs() < 0.02, "w={w} title/artist");
            assert!((artist / album - 1.0).abs() < 0.02, "w={w} artist/album");
            // 时长列右缘必须落在内容内缘，行底才不会被切
            assert!((right - (l.content_right() - COL_PAD)).abs() < 0.5);
        }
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
