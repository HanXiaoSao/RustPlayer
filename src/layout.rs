//! 纯几何：标题栏 / 侧栏 / 内容 / 底栏的矩形与方法。
use winapi::shared::windef::RECT;
use crate::state::View;

// ---------------------------------------------------------------------------
// Layout - sidebar / content / floating bar, under a self-drawn title strip
// ---------------------------------------------------------------------------
/// 侧栏一级导航项数（全部歌曲 / 歌手 / 专辑 / 最近播放 / 歌单）。
/// 增删导航项只改这里：分隔线、队列入口、文件夹标题都会自动跟着走。
pub(crate) const NAV_ITEMS: usize = 5;

pub(crate) const TITLE_H: f32 = 56.0;
/// 歌曲行高与歌手分组标题行高。列表的行不再等距（分组时混排两种高度），
/// 所有滚动/命中都以 `State::row_y` 为准，这两个常量只用于构建行表。
pub(crate) const ROW_H: f32 = 60.0;
pub(crate) const HEADER_H: f32 = 34.0;
/// 沉浸页歌词行距。歌词滚动位置 `State::lrc_y` 按这个步长对齐到当前行；
/// 放在 layout 是因为 `state::step_anim` 要推进它、`ui::immersive` 要读它。
pub(crate) const LYR_SLOT: f32 = 52.0;
/// 行右键菜单：宽固定，项高 40（与 §2.3 的命中区 ≥40 一致）。
pub(crate) const CTX_W: f32 = 208.0;
pub(crate) const CTX_ITEM_H: f32 = 36.0;

/// 内容区头部网格：标题独占一行，其余控件全部落在同一条控制行上。
pub(crate) const HEAD_TITLE_TOP: f32 = 6.0;
pub(crate) const HEAD_ROW_TOP: f32 = 34.0;
pub(crate) const HEAD_ROW_H: f32 = 30.0;
/// 低于这个内容宽度（约 832px 窗口），头部右侧控件会与模式组相撞，退化成"只画图标"
const HEAD_COMPACT_W: f32 = 600.0;
/// 再窄一点（约 720px 窗口）连退化形态都放不下，此时内容区已不可用，不做保证
/// 只有 debug 构建的 `check_head_row` 会用到它，release 下必须一起裁掉，
/// 否则留下 `dead_code` 警告。
#[cfg(debug_assertions)]
const HEAD_MIN_USABLE_W: f32 = 488.0;

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) side_x: f32,
    pub(crate) side_y: f32,
    pub(crate) side_w: f32,
    pub(crate) side_h: f32,
    pub(crate) main_x: f32,
    pub(crate) main_y: f32,
    pub(crate) main_w: f32,
    pub(crate) main_h: f32,
    pub(crate) bar_x: f32,
    pub(crate) bar_y: f32,
    pub(crate) bar_w: f32,
    pub(crate) bar_h: f32,
    pub(crate) card_w: f32,
    pub(crate) card_h: f32,
    pub(crate) gap_x: f32,
    pub(crate) gap_y: f32,
    pub(crate) cols: usize,
    pub(crate) row_h: f32,
    pub(crate) head_h: f32,
}

impl Layout {
    pub(crate) fn new(w: f32, h: f32) -> Layout {
        let pad = 10.0f32;
        // 悬浮药丸：72 高、底部留 16 —— 比贴底的 84 高条更轻，也不压内容
        let bar_h = 72.0f32;
        let bar_y = (h - 16.0 - bar_h).max(240.0);
        let side_w = 208.0f32;
        let side_x = pad;
        let side_y = TITLE_H;
        // 侧栏/内容区底边必须停在底栏上方 8px。原来减的是 pad(10) 而不是
        // side_y(44)，main_h 多出 34px，A-Z 最后两个字母直接被底栏盖掉。
        let side_h = (bar_y - 8.0 - side_y).max(120.0);
        let main_x = side_x + side_w + 12.0;
        let main_w = (w - main_x - pad).max(200.0);
        // 宫格：先定"能不能塞下一列"，再让卡片宽度吃掉剩余空间。
        // 原来固定 160 + 居中，导致卡片与分组标题、表格行都不在同一左缘（用户看到"没对齐左边"）。
        // 现在左对齐 + 卡片自适应，列数取"卡片仍 ≥140px"的最大值，封面 160 只会轻微缩小（≤0.98×）。
        let gap_x = 20.0f32;
        // 右侧留 28：A-Z 索引栏（-25..-7）与滚动条（-7..-4）都在这条带里，卡片不能钻进去
        let avail = (main_w - 36.0).max(40.0);
        let mut cols = 1usize;
        let mut card_w = avail;
        for n in (1..=12usize).rev() {
            let cw = (avail - (n as f32 - 1.0) * gap_x) / n as f32;
            if cw >= 140.0 {
                cols = n;
                card_w = cw.min(160.0);
                break;
            }
        }
        if cols == 1 && card_w > 160.0 { card_w = 160.0; }
        let l = Layout {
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
            // 封面 + 标题 + 艺术家 + 呼吸空间；少 10px 就会把最后一排的字裁掉
            card_h: card_w + 56.0,
            gap_x,
            gap_y: 26.0,
            cols,
            row_h: ROW_H,
            head_h: 86.0,
        };
        #[cfg(debug_assertions)]
        l.check_head_row();
        l
    }

    /// debug 构建下自检头部控制行：三组控件必须同高同顶、互不相交。
    /// 只在第一次构造 Layout 时打印，不会刷屏。
    #[cfg(debug_assertions)]
    fn check_head_row(&self) {
        use std::sync::Once;
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let (t, s, p) = (self.toggle_btn(), self.sort_btn(), self.play_all_btn());
            for (name, r) in [("sort", s), ("toggle", t), ("play_all", p)] {
                debug_assert_eq!(r.top, p.top, "{} 与播放键不在同一基线", name);
                debug_assert_eq!(r.bottom - r.top, HEAD_ROW_H as i32, "{} 高度不是控制行高", name);
            }
            debug_assert!(t.left - s.right >= 8, "排序与视图切换间距过小");
            debug_assert!(p.left - t.right >= 8, "视图切换与播放全部间距过小");
            // 内容区窄于可用下限时不再保证（此时列表本身已不可用）
            if self.main_w >= HEAD_MIN_USABLE_W {
                debug_assert!(p.right <= self.content_right() as i32, "播放全部未对齐安全边界");
            }
        });
    }

    /// window buttons live in the title strip, right aligned
    pub(crate) fn wbtn(&self, i: usize) -> RECT {
        let w = 40.0;
        let x = self.w - 8.0 - (3.0 - i as f32) * w;
        // 标题条 56 高、按钮 30：上下各留 13 才是垂直居中
        rect(x, 13.0, w, 30.0)
    }
    pub(crate) fn theme_btn(&self) -> RECT {
        rect(self.w - 8.0 - 3.0 * 40.0 - 40.0, 13.0, 34.0, 30.0)
    }
    // ---- 关闭确认对话框（自绘，居中卡片） -------------------------------
    pub(crate) fn confirm_card(&self) -> RECT {
        let (w, h) = (420.0f32, 214.0f32);
        rect((self.w - w) * 0.5, (self.h - h) * 0.5, w, h)
    }
    /// 两个动作键：0 = 最小化到托盘（次要），1 = 退出（主要）
    pub(crate) fn confirm_btn(&self, i: usize) -> RECT {
        let c = self.confirm_card();
        let (bw, bh) = if i == 0 { (148.0f32, 36.0f32) } else { (88.0f32, 36.0f32) };
        let right = c.right as f32 - 20.0;
        let x = if i == 0 { right - 88.0 - 10.0 - 148.0 } else { right - 88.0 };
        rect(x, c.bottom as f32 - 20.0 - bh, bw, bh)
    }
    /// 「记住我的选择」复选框
    pub(crate) fn confirm_check(&self) -> RECT {
        let c = self.confirm_card();
        rect(c.left as f32 + 20.0, c.bottom as f32 - 20.0 - 36.0 - 34.0, 20.0, 20.0)
    }
    /// 沉浸页左上角「返回」：向下箭头，点它退出沉浸
    pub(crate) fn imm_back_btn(&self) -> RECT {
        rect(16.0, 10.0, 34.0, 30.0)
    }
    /// 沉浸页右下角「收起」：原放大键移到此处（沉浸页里它只用于退出）
    pub(crate) fn imm_corner_btn(&self) -> RECT {
        rect(self.w - 50.0, self.h - 46.0, 34.0, 30.0)
    }

    /// 第一列卡片的左缘：与分组标题、表格行共用 `main_x + 4` 这条左基准线。
    /// （原来是居中对齐，卡片会比标题缩进几十像素，看起来"没对齐左边"。）
    pub(crate) fn grid_x(&self) -> f32 { self.main_x + 4.0 }
    /// first baseline of the table header; the album page has a shorter header
    pub(crate) fn table_top(&self, view: View) -> f32 {
        match view {
            View::Album(_) => self.main_y + 104.0,
            // 歌单页头部只有标题与右端按钮，比库头矮一截
            View::Playlist(_) | View::PlaylistAdd(_) => self.main_y + 96.0,
            _ => self.main_y + self.head_h - 8.0,
        }
    }
    /// first row of the table, below the column labels
    pub(crate) fn list_top(&self, view: View) -> f32 {
        self.table_top(view) + 38.0
    }
    pub(crate) fn list_view_h(&self, view: View) -> f32 {
        // 下界取 0 而不是 60：窗口很矮时宁可列表不可见，也不能让行溢出卡片
        (self.main_h - (self.list_top(view) - self.main_y) - 4.0).max(0.0)
    }
    pub(crate) fn grid_y(&self) -> f32 {
        self.main_y + self.head_h
    }
    pub(crate) fn grid_view_h(&self) -> f32 {
        (self.main_h - self.head_h - 6.0).max(0.0)
    }

    pub(crate) fn nav_rect(&self, i: usize) -> RECT {
        // 「音乐库」标签底边在 side_y+29，留 9px 呼吸再放第一项
        let y = self.side_y + 38.0 + i as f32 * 36.0;
        rect(self.side_x + 10.0, y, self.side_w - 20.0, 32.0)
    }

    /// 音乐库分组与「播放队列」之间的细分隔线。
    /// 位置由导航项数推导，**不要再写死 y** —— 增删一项导航时这里会自动跟着走。
    pub(crate) fn nav_divider_y(&self) -> f32 {
        self.side_y + 38.0 + NAV_ITEMS as f32 * 36.0 + 6.0
    }

    /// 侧栏「播放队列」独立入口，位于音乐库与文件夹之间
    pub(crate) fn queue_nav_rect(&self) -> RECT {
        let y = self.nav_divider_y() + 8.0;
        rect(self.side_x + 10.0, y, self.side_w - 20.0, 32.0)
    }

    /// 「播放队列」与「文件夹」之间的第二道分隔线
    pub(crate) fn queue_divider_y(&self) -> f32 {
        self.queue_nav_rect().bottom as f32 + 6.0
    }

    /// 底栏控制行中线：传输键、右侧功能键统一对齐到这里。
    pub(crate) fn bar_ctrl_y(&self) -> f32 { self.bar_y + self.bar_h * 0.5 }

    /// 中段传输键：窗口水平中心就是播放钮中心，左右严格对称。
    pub(crate) fn play_c(&self) -> (f32, f32) {
        (self.bar_x + self.bar_w * 0.5, self.bar_ctrl_y())
    }
    pub(crate) fn prev_c(&self) -> (f32, f32) {
        (self.play_c().0 - 56.0, self.bar_ctrl_y())
    }
    pub(crate) fn next_c(&self) -> (f32, f32) {
        (self.play_c().0 + 56.0, self.bar_ctrl_y())
    }
    /// 播放模式：**单键**轮换三态（列表循环 → 单曲循环 → 随机），放在传输组最左。
    /// 旧版把随机与循环拆成两个开关，挤在一起看不清，现合并回一颗。
    pub(crate) fn mode_c(&self) -> (f32, f32) {
        (self.play_c().0 - 108.0, self.bar_ctrl_y())
    }

    /// 左区封面：56，左侧留 20，与文字块垂直居中
    pub(crate) fn bar_cover(&self) -> (f32, f32, f32) {
        let cs = 56.0;
        (self.bar_x + 20.0, self.bar_y + (self.bar_h - cs) * 0.5, cs)
    }
    /// 左区文字起点：封面右缘 + 16
    pub(crate) fn bar_text_x(&self) -> f32 {
        let (cx, _, cs) = self.bar_cover();
        cx + cs + 16.0
    }
    /// 左区文字右界：止于传输组最左键（模式键 20 半径）再让 20，标题不会顶到按钮。
    /// 原来固定"模式键 -40"，窄窗时文字块会被压到 80px，标题全变省略号。
    pub(crate) fn bar_text_right(&self) -> f32 {
        (self.mode_c().0 - 40.0).max(self.bar_text_x() + 120.0)
    }
    /// 曲名中线：底栏内腔的第一行（72 高内腔，上留 26）
    pub(crate) fn bar_title_y(&self) -> f32 { self.bar_y + 26.0 }
    /// 歌手中线：第二行。时间标签与它同一行右对齐，不再往线下挤。
    pub(crate) fn bar_sub_y(&self) -> f32 { self.bar_y + 44.0 }

    /// Apple Music 式融合：进度条长在「歌名 / 歌手」正下方，与文字共用一列，
    /// 不再横贯整条底栏 —— 这是用户明确要求"直接抄"的那一处。
    pub(crate) fn progress(&self) -> (f32, f32, f32, f32) {
        let x = self.bar_text_x();
        let w = (self.bar_text_right() - x).max(80.0);
        (x, self.bar_y + 57.0, w, 3.0)
    }
    /// 时间标签落点：与进度线同一行、贴文字块右端（线上方 1px 内居中对齐）。
    /// 底栏现在把「已播 / 总长」放在歌手行右端，这一格留给沉浸页复用。
    #[allow(dead_code)]
    pub(crate) fn bar_time_y(&self) -> f32 { self.progress().1 + 1.5 }

    pub(crate) fn bar_right(&self) -> f32 { self.bar_x + self.bar_w }
    /// 右侧四键：从右缘向内每 40 一颗（更多 / 队列 / 音量 / 沉浸），等距、与 Apple 一致
    pub(crate) fn more_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - 34.0, self.bar_ctrl_y())
    }
    pub(crate) fn list_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - 74.0, self.bar_ctrl_y())
    }
    /// 音量键：点它才展开竖向滑轨（Apple Music 的做法），收起时只是一颗喇叭
    pub(crate) fn vol_btn_c(&self) -> (f32, f32) {
        (self.bar_right() - 114.0, self.bar_ctrl_y())
    }
    pub(crate) fn immersive_c(&self) -> (f32, f32) {
        (self.bar_right() - 154.0, self.bar_ctrl_y())
    }
    /// 音量浮层：展开时在音量键正上方画一条竖向细轨，只在展开时存在。
    /// 返回 (轨道 x, 轨道顶, 轨道宽, 轨道高)；`open == false` 时高度 0。
    pub(crate) fn volume(&self, open: bool) -> (f32, f32, f32, f32) {
        let (cx, cy) = self.vol_btn_c();
        if !open {
            return (cx - 1.5, cy, 3.0, 0.0);
        }
        let h = 88.0;
        (cx - 2.0, cy - 26.0 - h, 4.0, h)
    }
    /// 音量浮层底板（圆角药丸），命中与绘制共用
    pub(crate) fn vol_pop_rect(&self) -> RECT {
        let (cx, cy) = self.vol_btn_c();
        let (_, ty, _, th) = self.volume(true);
        rect(cx - 17.0, ty - 12.0, 34.0, th + 24.0 + (cy - 26.0 - (ty + th)).max(0.0))
    }
    /// 「更多」菜单：贴着按钮上方弹出，右边缘与按钮对齐。
    /// 高度必须跟菜单项数一致（现在 2 项），否则底部会留一条点不动的空白。
    pub(crate) fn bar_menu_rect(&self) -> RECT {
        let (mx, my) = self.more_btn_c();
        let w = 184.0f32;
        let h = crate::ui::player_bar::BAR_MENU_ITEMS as f32 * 36.0 + 12.0;
        rect(mx + 16.0 - w, my - h - 20.0, w, h)
    }
    pub(crate) fn bar_menu_item(&self, i: usize) -> RECT {
        let m = self.bar_menu_rect();
        rect(m.left as f32 + 6.0, m.top as f32 + 6.0 + i as f32 * 36.0,
             (m.right - m.left) as f32 - 12.0, 36.0)
    }
    /// 右下角播放队列弹窗：贴在底栏上方，右边缘和内容区对齐。
    pub(crate) fn queue_rect(&self) -> RECT {
        let w = 340.0f32;
        let h = (self.bar_y - self.main_y - 32.0).min(400.0).max(180.0);
        rect(self.main_x + self.main_w - w - 14.0, self.bar_y - h - 12.0, w, h)
    }
    pub(crate) fn queue_header_h(&self) -> f32 { 46.0 }
    pub(crate) fn queue_row_h(&self) -> f32 { 42.0 }
    pub(crate) fn queue_list_top(&self) -> f32 {
        self.queue_rect().top as f32 + self.queue_header_h()
    }
    pub(crate) fn queue_list_h(&self) -> f32 {
        let r = self.queue_rect();
        // 底边留 8px 内边距；不允许出现"负数抬高到 40"把行顶出面板
        ((r.bottom - r.top) as f32 - self.queue_header_h() - 8.0).max(0.0)
    }
    pub(crate) fn queue_close_btn(&self) -> RECT {
        let r = self.queue_rect();
        rect(r.right as f32 - 26.0, r.top as f32 + 11.0, 20.0, 24.0)
    }

    /// 队列弹窗标题栏的「清空」
    pub(crate) fn queue_clear_btn(&self) -> RECT {
        let r = self.queue_rect();
        rect(r.right as f32 - 78.0, r.top as f32 + 11.0, 44.0, 24.0)
    }

    /// 队列独立页右上角的「清空队列」胶囊（与「播放全部」同高）
    pub(crate) fn queue_page_clear_btn(&self) -> RECT {
        let right = self.main_x + self.main_w - 12.0;
        rect(right - 96.0, self.main_y + 12.0, 96.0, 30.0)
    }

    /// 视图切换：图标键，放在排序与播放全部之间。
    pub(crate) fn toggle_btn(&self) -> RECT {
        let b = self.play_all_btn();
        rect(b.left as f32 - HEAD_ROW_H - 8.0, b.top as f32, HEAD_ROW_H, HEAD_ROW_H)
    }
    /// 排序靠左，播放全部固定在头部右侧锚点。
    pub(crate) fn sort_btn(&self) -> RECT {
        let w = if self.head_compact() { 100.0 } else { 140.0 };
        rect(self.main_x + 4.0, self.main_y + HEAD_ROW_TOP, w, HEAD_ROW_H)
    }
    /// sidebar folder rows, under the 文件夹 label
    pub(crate) fn folder_nav_rect(&self, i: usize) -> RECT {
        let y = self.folders_header().bottom as f32 + i as f32 * 32.0;
        rect(self.side_x + 10.0, y, self.side_w - 20.0, 28.0)
    }

    /// 文件夹列表随窗口高度伸缩：多高就显示几行，不跟底部的「设置」抢位置。
    pub(crate) fn folder_rows_capacity(&self) -> usize {
        let bottom = self.settings_rect().top as f32 - 8.0;
        let first = self.side_y + 344.0;
        (((bottom - first) / 32.0).floor().max(0.0)) as usize
    }

    // ------------------------------------------------------------------
    // 歌单页：总览（一行一个歌单）与详情页头部的四个胶囊
    // ------------------------------------------------------------------
    /// 歌单总览第一行的 y
    pub(crate) fn pl_rows_top(&self) -> f32 { self.main_y + 96.0 }
    pub(crate) fn pl_row_h(&self) -> f32 { ROW_H }
    pub(crate) fn pl_row(&self, i: usize) -> RECT {
        self.content_row(self.pl_rows_top() + i as f32 * self.pl_row_h())
    }
    pub(crate) fn pl_view_h(&self) -> f32 {
        (self.main_y + self.main_h - 8.0 - self.pl_rows_top()).max(0.0)
    }
    pub(crate) fn pl_max_scroll(&self, n: usize) -> f32 {
        (n as f32 * self.pl_row_h() - self.pl_view_h()).max(0.0)
    }
    /// 行尾删除键（24×24），与设置页的删除键同一套尺寸
    pub(crate) fn pl_delete_btn(&self, i: usize) -> RECT {
        let r = self.pl_row(i);
        rect(r.right as f32 - 40.0, r.top as f32 + 14.0, 24.0, 24.0)
    }
    /// 总览页头部的「新建歌单」
    pub(crate) fn pl_new_btn(&self) -> RECT {
        rect(self.content_right() - 104.0, self.main_y + 14.0, 104.0, 34.0)
    }
    /// 详情页头部：播放全部 / 添加歌曲 / 重命名（自右向左排）
    pub(crate) fn pl_play_all_btn(&self) -> RECT {
        self.play_all_btn()
    }
    pub(crate) fn pl_add_btn(&self) -> RECT {
        let p = self.pl_play_all_btn();
        rect(p.left as f32 - 100.0, p.top as f32, 92.0, 34.0)
    }
    pub(crate) fn pl_rename_btn(&self) -> RECT {
        let a = self.pl_add_btn();
        rect(a.left as f32 - 84.0, a.top as f32, 76.0, 34.0)
    }
    /// 「添加歌曲」页的「完成」与重命名键同位
    pub(crate) fn pl_done_btn(&self) -> RECT { self.pl_rename_btn() }
    /// 改名时真正的 EDIT 子窗口就摆在这个框里（与标题同基线、同字号）
    pub(crate) fn pl_title_box(&self) -> RECT {
        rect(self.main_x + 46.0, self.main_y + 2.0, 320.0, 34.0)
    }

    /// 专辑页标题左侧的返回键：图标 10px，但命中区给到 36px
    pub(crate) fn album_back_btn(&self) -> RECT {
        rect(self.main_x + 2.0, self.main_y + 10.0, 36.0, 36.0)
    }

    /// sidebar entry, pinned above the library stats
    pub(crate) fn settings_rect(&self) -> RECT {
        rect(self.side_x + 10.0, self.side_y + self.side_h - 106.0, self.side_w - 20.0, 36.0)
    }
    /// 设置根页：一行一个设置项（扫描音乐 / 主题 / 播放 / 关闭窗口）
    pub(crate) fn settings_root_row(&self, i: usize) -> RECT {
        self.content_row(self.main_y + 92.0 + i as f32 * ROW_H)
    }
    /// 子页面左上角的「返回」键
    pub(crate) fn settings_back_btn(&self) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 12.0, 34.0, 30.0)
    }
    /// 子页面标题的起点（给返回键留出位置）
    pub(crate) fn settings_sub_title_x(&self) -> f32 { self.main_x + 46.0 }
    /// 主题页的配色方块：每行 3 个
    pub(crate) fn settings_theme_cell(&self, i: usize) -> RECT {
        let cw = ((self.main_w - 24.0) / 3.0).min(190.0);
        let col = (i % 3) as f32;
        let row = (i / 3) as f32;
        rect(self.main_x + 4.0 + col * (cw + 8.0), self.main_y + 92.0 + row * 116.0, cw, 104.0)
    }
    /// 扫描音乐页：添加文件夹 / 重新扫描
    pub(crate) fn settings_add_btn(&self) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 92.0, 168.0, 36.0)
    }
    pub(crate) fn settings_rescan_btn(&self) -> RECT {
        rect(self.main_x + 182.0, self.main_y + 92.0, 96.0, 36.0)
    }
    /// 扫描音乐页：已添加文件夹的一行
    pub(crate) fn settings_row(&self, i: usize) -> RECT {
        self.content_row(self.settings_list_top() + i as f32 * ROW_H)
    }
    pub(crate) fn settings_remove(&self, i: usize) -> RECT {
        let r = self.settings_row(i);
        rect(r.right as f32 - 34.0, r.top as f32 + 9.0, 24.0, 24.0)
    }
    /// 扫描音乐页：文件夹列表的可视区（顶端 / 高度 / 滚动上限）
    pub(crate) fn settings_list_top(&self) -> f32 { self.main_y + 172.0 }
    pub(crate) fn settings_list_h(&self) -> f32 {
        (self.main_y + self.main_h - 28.0 - self.settings_list_top()).max(0.0)
    }
    pub(crate) fn settings_max_scroll(&self, n: usize) -> f32 {
        (n as f32 * ROW_H - self.settings_list_h()).max(0.0)
    }
    /// 播放页：ReplayGain 开关
    pub(crate) fn settings_rg_toggle(&self) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 92.0, (self.main_w - 8.0).min(460.0), 28.0)
    }
    /// 关闭窗口页：三选一的选项行（0 询问 / 1 最小化到托盘 / 2 直接退出）
    pub(crate) fn settings_close_opt(&self, i: usize) -> RECT {
        rect(self.main_x + 4.0, self.main_y + 92.0 + i as f32 * 30.0,
             (self.main_w - 8.0).min(460.0), 28.0)
    }
    /// 多选浮动条：内容区底部居中的一条胶囊，浮在列表之上。
    pub(crate) fn sel_bar(&self) -> RECT {
        // 左计数 96 + 4×96 按钮 + 3×8 间距 + 左右各 12 内边距
        let w = 528.0;
        let h = 44.0;
        let x = self.main_x + (self.main_w - w) * 0.5;
        let y = self.main_y + self.main_h - h - 22.0;
        rect(x, y, w, h)
    }
    /// 浮动条内的第 i 个动作键：下一首播放 / 加入队列 / 收藏 / 取消
    pub(crate) fn sel_btn(&self, i: usize) -> RECT {
        let b = self.sel_bar();
        let bw = 96.0;
        let gap = 8.0;
        let x = b.left as f32 + 12.0 + 96.0 + 12.0 + i as f32 * (bw + gap);
        rect(x, b.top as f32 + 7.0, bw, 30.0)
    }

    /// the "add a folder" call to action inside the empty library state
    pub(crate) fn empty_add_btn(&self) -> RECT {
        let mid = self.main_y + self.head_h + (self.main_h - self.head_h) * 0.5;
        rect(self.main_x + self.main_w * 0.5 - 84.0, mid + 42.0, 168.0, 40.0)
    }

    /// A-Z rail: a narrow column hugging the right edge of the content
    /// 底部留 14px：最后一个字母 "#" 原来正好压在卡片圆角上，被切掉一半
    pub(crate) fn az_area(&self, view: View, grid: bool) -> RECT {
        let h = if grid { self.grid_view_h() } else { self.list_view_h(view) };
        let top = if grid { self.grid_y() } else { self.list_top(view) };
        rect(self.main_x + self.main_w - 25.0, top, 18.0, (h - 14.0).max(0.0))
    }
    pub(crate) fn az_slot(&self, area: RECT, i: usize, n: usize) -> RECT {
        let h = (area.bottom - area.top) as f32 / n as f32;
        rect(area.left as f32, area.top as f32 + i as f32 * h,
             (area.right - area.left) as f32, h)
    }

    /// search field, centred in the self-drawn title strip. Clamped so a narrow
    /// window cannot push it under the theme / immersive buttons.
    pub(crate) fn search_box(&self) -> RECT {
        let w = 320.0f32;
        let min_left = 168.0f32;
        // 右侧按钮组：窗口三键 120 + 主题 40 = 160，再留 16 间隙
        let max_left = (self.w - 176.0 - w).max(min_left);
        let left = ((self.w - w) * 0.5).clamp(min_left, max_left);
        rect(left, 15.0, w, 26.0)
    }

    /// 库头「播放全部」：控制行右侧固定锚点。窄窗退化为图标键。
    pub(crate) fn play_all_btn(&self) -> RECT {
        if self.head_compact() {
            rect(self.content_right() - 30.0, self.main_y + HEAD_ROW_TOP, 30.0, HEAD_ROW_H)
        } else {
            rect(self.content_right() - 96.0, self.main_y + HEAD_ROW_TOP, 96.0, HEAD_ROW_H)
        }
    }
    /// 副标题放在排序与右侧图标之间，控制行统一留出呼吸间距。
    pub(crate) fn head_sub_left(&self) -> f32 {
        self.sort_btn().right as f32 + 12.0
    }
    /// 副标题可用宽度：夹在排序与视图切换之间
    pub(crate) fn head_sub_max(&self) -> f32 {
        (self.toggle_btn().left as f32 - self.head_sub_left() - 8.0).max(40.0)
    }
    /// 内容区过窄时，头部只保留图标形态，避免与右侧控件重叠
    pub(crate) fn head_compact(&self) -> bool { self.main_w < HEAD_COMPACT_W }
    /// the whole 文件夹 caption row toggles the list, not just the arrow
    pub(crate) fn folders_header(&self) -> RECT {
        let y = self.queue_divider_y() + 8.0;
        rect(self.side_x + 8.0, y, self.side_w - 16.0, 26.0)
    }
    /// arrow inside the header, right aligned - drawing only
    pub(crate) fn folders_toggle(&self) -> RECT {
        let h = self.folders_header();
        rect(h.right as f32 - 22.0, h.top as f32 + 4.0, 14.0, 18.0)
    }
    /// 定位当前播放：上移 16px，避开 A-Z 栏末尾的 Y / Z
    pub(crate) fn locate_btn(&self) -> RECT {
        rect(self.main_x + self.main_w - 84.0, self.main_y + self.main_h - 120.0, 34.0, 34.0)
    }
    pub(crate) fn menu_rect(&self) -> RECT {
        let b = self.sort_btn();
        // 排序只剩两项（歌曲名 / 歌手），菜单高度跟着收
        rect(b.left as f32 + 2.0, b.bottom as f32 + 6.0, 112.0, 2.0 * 34.0 + 10.0)
    }
    pub(crate) fn menu_item(&self, i: usize) -> RECT {
        let m = self.menu_rect();
        rect(m.left as f32 + 5.0, m.top as f32 + 5.0 + i as f32 * 34.0,
             (m.right - m.left) as f32 - 10.0, 34.0)
    }
    /// 内容区右侧安全边界：表格时长列、工具栏胶囊、A-Z 栏都从这条线往左排，
    /// 让「排序胶囊 / 播放全部胶囊 / 时长文字」的右缘落在同一条竖线上。
    pub(crate) fn content_right(&self) -> f32 { self.main_x + self.main_w - 48.0 }
    /// 内容型列表共用的行矩形：同一左边距、全内容宽度与 ROW_H 行高。
    pub(crate) fn content_row(&self, y: f32) -> RECT {
        rect(self.main_x + 4.0, y, self.main_w - 8.0, ROW_H)
    }

    /// x of the title / artist / album columns and the right edge for duration
    pub(crate) fn cols(&self) -> (f32, f32, f32, f32) {
        let x0 = self.main_x + 4.0;
        let w = self.main_w - 8.0;
        // 行首封面 40（左边距 6）→ 标题 68：封面前右缘 46，留 22px 呼吸位。
        // 原来 48 只有 2px 缝，封面和歌名是贴着画的，看着就是"挤在一起"。
        let idx_w = 68.0;
        let dur_w = 64.0;
        // 原来 24%/20% + 上限 250/210，宽窗口下歌曲列吃掉 600+，专辑列反复被省略号截断。
        // 改成 28%/22%，让「专辑」拿到能容下常见专辑名的宽度。
        let album_w = (w * 0.28).clamp(150.0, 360.0);
        let artist_w = (w * 0.22).clamp(130.0, 280.0);
        let title_x = x0 + idx_w;
        let artist_x = x0 + w - dur_w - album_w - artist_w;
        let album_x = artist_x + artist_w;
        (title_x, artist_x, album_x, self.content_right())
    }

    pub(crate) fn title_panel(&self) -> RECT {
        rect(0.0, 0.0, self.w, TITLE_H)
    }
    /// 侧栏面板：**顶边从 side_y 开始**，不再 -6。原来 top=38 与标题条（0..44）重叠 6px，
    /// 滚动只脏 main 却连带重绘标题条，而且 elevate 的阴影画在面板外会逐帧叠加 → 标题闪。
    pub(crate) fn side_panel(&self) -> RECT {
        rect(self.side_x - 6.0, self.side_y, self.side_w + 12.0, self.side_h + 6.0)
    }
    pub(crate) fn main_panel(&self) -> RECT {
        rect(self.main_x - 6.0, self.main_y, self.main_w + 12.0, self.main_h + 6.0)
    }
    pub(crate) fn bar_panel(&self) -> RECT {
        rect(self.bar_x - 26.0, self.bar_y - 24.0, self.bar_w + 52.0, self.bar_h + 44.0)
    }

    /// 行右键菜单的总框：宽度固定，高度按项数长；坐标会被夹进客户区，
    /// 免得贴着右下角弹出时被裁掉一半。
    pub(crate) fn ctx_rect(&self, x: f32, y: f32, n: usize) -> RECT {
        let w = CTX_W;
        let h = n as f32 * CTX_ITEM_H + 12.0;
        rect((x).min(self.w - w - 8.0).max(8.0), (y).min(self.h - h - 8.0).max(8.0), w, h)
    }

    /// 菜单里第 `i` 项的可点区域（左右各留 6，项间无缝，靠圆角底盘区分）。
    pub(crate) fn ctx_item(&self, menu: RECT, i: usize) -> RECT {
        rect(
            menu.left as f32 + 6.0,
            menu.top as f32 + 6.0 + i as f32 * CTX_ITEM_H,
            (menu.right - menu.left) as f32 - 12.0,
            CTX_ITEM_H,
        )
    }
}

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> RECT {
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

pub(crate) fn rect_hit(r: &RECT, x: f32, y: f32) -> bool {
    x >= r.left as f32 && x < r.right as f32 && y >= r.top as f32 && y < r.bottom as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_rows_share_dimensions_and_header_actions_are_ordered() {
        let l = Layout::new(1280.0, 800.0);
        let rows = [l.pl_row(0), l.settings_root_row(0), l.settings_row(0)];
        for r in rows {
            assert_eq!(r.right - r.left, l.main_w as i32 - 8);
            assert_eq!(r.bottom - r.top, ROW_H as i32);
        }

        let sort = l.sort_btn();
        let toggle = l.toggle_btn();
        let play = l.play_all_btn();
        assert!(sort.right < toggle.left);
        assert!(toggle.right < play.left);
        assert_eq!(play.right, l.content_right() as i32);
    }
}
