//! 歌曲行的唯一绘制出口：歌曲表与搜索结果共用。
//!
//! 以前两处各写一份「序号 + 标题 + 歌手 + 专辑 + 时长 + 红心」，
//! 改列宽或改悬停权重都要同步改两遍。现在只留这一份，
//! 调用方只负责算出 y / 行高 / 序号 / 四个列锚点。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::render::gfx::{cover_placeholder, ellipsize, fill_round, glyph_heart, text_center_y,
                          text_right_center_y, GdipCreatePen1, GdipDeletePen, GdipDrawLine};
use crate::theme::scale::{F_LG, F_SM, F_XS, W_MED, W_REG, W_SEMI};
use crate::theme::{c_accent, c_dim, c_mute, c_text2, g_accent, g_dim, ga, hov, th};

/// 行尾图标：同一个位置、同一份命中（`Hit::heart`），语义由视图决定。
/// 歌曲库是红心，歌单页是「移出」，添加页是「加入 / 已加入」。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowIcon {
    Heart,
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
    pub(crate) liked: bool,
    /// 行尾图标形态（红心 / 移出 / 加入 / 已加入）
    pub(crate) icon: RowIcon,
    /// 该曲所属专辑的封面（画在序号位）。没有就退回显示序号。
    pub(crate) cover: Option<&'a crate::render::cover::Cover>,
}

/// 音质标签：24bit 或 >48kHz 记 Hi-Res，其余 16bit 记 SQ，压缩格式不给标签。
/// 判断只用扫描时读到的 STREAMINFO，不额外读盘。
pub(crate) fn quality_tag(t: &Track) -> Option<(&'static str, (u8, u8, u8))> {
    if t.rate == 0 || t.bits == 0 { return None; }
    // 强调色只留给主操作/选中/进度（§2.3.1）：SQ 不再用绿色，改中性灰；
    // Hi-Res 保留一档淡金做区分，且只在真正的高规格文件上出现。
    if t.bits >= 24 || t.rate > 48_000 {
        Some(("HR", (0xC9, 0x9A, 0x4E)))
    } else if t.bits >= 16 {
        Some(("SQ", (0x8E, 0x8E, 0x93)))
    } else {
        None
    }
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
    // 标题独占整列宽：音质标签已移除。
    // 原来标签只在无损文件上出现，有标签的行标题被挤短、没标签的行又空一截，
    // 一列里长短不齐反而比不看音质更乱。
    let title = ellipsize(hdc, &t.title, F_LG, weight, ((ax - tx - 12.0) as i32).max(24));
    text_center_y(hdc, &title, tx, mid as f32,
                  if r.cur { c_accent() } else { c_text2() }, F_LG, weight);

    // 缺元数据时画一个安静的破折号，比满屏「未知艺术家」干净（歌手/专辑聚合仍归「未知」桶）
    let artist = if t.artist.is_empty() { "—".to_string() } else { t.artist.clone() };
    let artist = ellipsize(hdc, &artist, F_SM, W_MED, ((alx - ax - 12.0) as i32).max(24));
    text_center_y(hdc, &artist, ax, mid as f32,
                  if r.cur { c_dim() } else { c_mute() }, F_SM, W_MED);

    let album = if t.album.is_empty() { "—".to_string() } else { t.album.clone() };
    let album = ellipsize(hdc, &album, F_SM, W_REG, ((right - alx - 100.0) as i32).max(24));
    text_center_y(hdc, &album, alx, mid as f32, c_mute(), F_SM, W_REG);

    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    // 时长不再跟 accent 一起强调：强调色只留给标题与指示条
    text_right_center_y(hdc, &dur, right, mid as f32, c_mute(), F_XS, W_REG);

    // 行尾图标夹在专辑列与时长之间：已收藏常亮，未收藏只在悬停显形，
    // 这样一行没被喜欢过也能看出这里有个可点的红心。
    let hcx = right - 52.0;
    let hcy = r.y + r.h * 0.5;
    match r.icon {
        RowIcon::Heart => {
            if r.liked {
                glyph_heart(g, hcx, hcy, 8.0, g_accent());
            } else if r.hover {
                glyph_heart(g, hcx, hcy, 8.0, g_dim());
            }
        }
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
