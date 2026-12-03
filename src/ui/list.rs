//! 歌曲行的唯一绘制出口：歌曲表与搜索结果共用。
//!
//! 以前两处各写一份「序号 + 标题 + 歌手 + 专辑 + 时长 + 红心」，
//! 改列宽或改悬停权重都要同步改两遍。现在只留这一份，
//! 调用方只负责算出 y / 行高 / 序号 / 四个列锚点。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::render::gfx::{cover_placeholder, fill_round, label, label_right,
                          GdipCreatePen1, GdipDeletePen, GdipDrawLine};
use crate::theme::scale::{F_LG, F_SM, F_XS, W_MED, W_REG, W_SEMI};
use crate::theme::{c_accent, c_dim, c_mute, c_text2, g_accent, g_dim, g_mute, g_text, ga, hov, th};

/// 行尾图标：同一个位置、同一份命中，语义由视图决定。
/// 歌单页是「移出」，添加页是「加入 / 已加入」。**收藏（红心）已移除**。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowIcon {
    None,
    Remove,
    Add,
    Check,
}

/// 列表行底色：当前曲 > 按下 > 单击选中 > 悬停。四级权重只在这里定义一次，
/// 歌曲表 / 队列 / 搜索结果共用，避免三处各写一套 hov 值而慢慢跑偏。
pub(crate) unsafe fn row_backdrop(g: *mut c_void, x: f32, y: f32, w: f32, row_h: f32,
                                  cur: bool, held: bool, picked: bool, hover: bool) {
    let a = if cur { th().sel_a }
            else if held { th().chip_a + 8 }
            else if picked { th().chip_a + 4 }
            else if hover { th().hover_a }
            else { return };
    fill_round(g, x, y + 3.0, w, row_h - 6.0, 10.0, hov(a));
    // 当前曲：左侧 2.5px accent 竖条。Lycia 用整块填充，竖条更轻、也不抢标题
    if cur {
        fill_round(g, x + 3.0, y + row_h * 0.5 - 9.0, 2.5, 18.0, 1.25, g_accent());
    }
}

/// 一行歌曲的全部可变信息。列锚点来自 `Layout::cols()`，行高由调用方给：
/// 歌曲表里有 34px 的歌手分组标题行，搜索结果恒为 `ROW_H`。
pub(crate) struct TrackRow<'a> {
    pub(crate) track: &'a Track,
    /// 行顶（内容坐标，未减滚动）
    pub(crate) y: f32,
    pub(crate) h: f32,
    /// (标题, 歌手, 专辑, 内容右边界)
    pub(crate) cols: (f32, f32, f32, f32),
    /// 行块左缘与宽度（悬停/选中色块的范围）
    pub(crate) x0: f32,
    pub(crate) w: f32,
    pub(crate) cur: bool,
    pub(crate) hover: bool,
    pub(crate) picked: bool,
    pub(crate) held: bool,
    /// 行尾图标形态（移出 / 加入 / 已加入）
    pub(crate) icon: RowIcon,
    /// 该曲所属专辑的封面（画在序号位）。没有就退回显示序号。
    pub(crate) cover: Option<&'a crate::render::cover::Cover>,
    /// 行尾第二图标：队列页要在红心右边再放一个移除叉
    pub(crate) second: Option<RowIcon>,
}


pub(crate) unsafe fn track_row(g: *mut c_void, hdc: HDC, r: &TrackRow) {
    let (tx, ax, alx, right) = r.cols;
    row_backdrop(g, r.x0, r.y, r.w, r.h, r.cur, r.held, r.picked, r.hover);
    // 行分隔：1px 极淡的横线，滚起来才有"表格"的秩序感（铃音用 border-b 5%）
    fill_round(g, r.x0 + 6.0, r.y + r.h - 1.0, r.w - 12.0, 1.0, 0.5, hov(7));

    let mid = (r.y + r.h * 0.5) as i32;
    // 序号位：40px 圆角封面（没有封面退回序号）。当前曲在封面上叠三根竖条。
    let cs = 40.0;
    let cx0 = r.x0 + 6.0;
    let cy0 = mid as f32 - cs * 0.5;
    if let Some(c) = r.cover {
        c.paint(g, cx0, cy0, cs, 8.0);
    }
    if r.cur {
        if r.cover.is_some() {
            fill_round(g, cx0, cy0, cs, cs, 8.0, ga(150, (0, 0, 0)));
        }
        let (bw, gap) = (2.4f32, 4.0f32);
        let total = bw * 3.0 + gap * 2.0;
        let bx = cx0 + (cs - total) * 0.5;
        for (k, hh) in [6.0f32, 12.0, 8.5].iter().enumerate() {
            fill_round(g, bx + k as f32 * (bw + gap), mid as f32 - hh * 0.5,
                       bw, *hh, 1.2, g_accent());
        }
    } else if r.cover.is_none() {
        // 没有内嵌封面：画同专辑同色的占位卡（key 用专辑名，同专辑永远同色），
        // 比一列灰音符块干净，也不会和真实封面混在一起看不出区别。
        let tk = r.track;
        let key = if tk.album.is_empty() { tk.title.as_str() } else { tk.album.as_str() };
        cover_placeholder(g, hdc, cx0, cy0, cs, 8.0, key);
    }

    let t = r.track;
    let weight = if r.cur { W_SEMI } else { W_MED };
    let cy = mid as f32;
    // 标题独占整列宽：音质标签已移除。
    // 原来标签只在无损文件上出现，有标签的行标题被挤短、没标签的行又空一截，
    // 一列里长短不齐反而比不看音质更乱。
    label(hdc, &t.title, tx, cy, ax - tx - 12.0,
          if r.cur { c_accent() } else { c_text2() }, F_LG, weight);

    // 缺元数据时画一个安静的破折号，比满屏「未知艺术家」干净（歌手/专辑聚合仍归「未知」桶）
    label(hdc, if t.artist.is_empty() { "—" } else { &t.artist }, ax, cy,
          alx - ax - 12.0, if r.cur { c_dim() } else { c_mute() }, F_SM, W_MED);

    label(hdc, if t.album.is_empty() { "—" } else { &t.album }, alx, cy,
          right - alx - 100.0, c_mute(), F_SM, W_REG);

    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    // 时长不再跟 accent 一起强调：强调色只留给标题与指示条
    label_right(hdc, &dur, right, cy, 60.0, c_mute(), F_XS, W_REG);

    // 行尾图标夹在专辑列与时长之间（收藏功能已移除，这里只剩歌单的移出/加入）
    let hcx = right - 52.0;
    let hcy = r.y + r.h * 0.5;
    match r.icon {
        RowIcon::None => {}
        // 歌单页的「移出」：悬停才现形，避免满屏叉号
        RowIcon::Remove => {
            if r.hover {
                let col = if r.cur { g_accent() } else { g_dim() };
                stroke_cross(g, hcx, hcy, 4.6, col);
            }
        }
        // 添加页：已加入实心勾，未加入的加号只在悬停变色
        RowIcon::Add => {
            let col = if r.hover { g_accent() } else { g_dim() };
            stroke_plus(g, hcx, hcy, 5.0, col);
        }
        RowIcon::Check => {
            let col = g_accent();
            stroke_check(g, hcx, hcy, col);
        }
    }

    // 第二个行尾键：队列页在红心右边再放一个「移除」，
    // 与主图标同一套细线，但只在悬停 / 选中 / 正在播时出现
    if let Some(RowIcon::Remove) = r.second {
        if r.hover || r.picked || r.cur {
            let col = if r.hover { g_text() } else { g_mute() };
            stroke_cross(g, right - 8.0, hcy, 4.6, col);
        }
    }
}

/// 行尾「×」：两条 1.6px 对角线（与 A-Z / 删除键同一套细线语言）
unsafe fn stroke_cross(g: *mut c_void, cx: f32, cy: f32, r: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.6, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - r, cy - r, cx + r, cy + r);
        GdipDrawLine(g, pen, cx - r, cy + r, cx + r, cy - r);
        GdipDeletePen(pen);
    }
}

/// 行尾「＋」：歌单与 A-Z 一样的细线加号
unsafe fn stroke_plus(g: *mut c_void, cx: f32, cy: f32, r: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.8, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - r, cy, cx + r, cy);
        GdipDrawLine(g, pen, cx, cy - r, cx, cy + r);
        GdipDeletePen(pen);
    }
}

/// 行尾「✓」：已加入歌单
unsafe fn stroke_check(g: *mut c_void, cx: f32, cy: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.8, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - 5.0, cy, cx - 1.0, cy + 4.0);
        GdipDrawLine(g, pen, cx - 1.0, cy + 4.0, cx + 5.0, cy - 4.0);
        GdipDeletePen(pen);
    }
}
