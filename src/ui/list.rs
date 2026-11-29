//! 歌曲行的唯一绘制出口：歌曲表与搜索结果共用。
//!
//! 以前两处各写一份「序号 + 标题 + 歌手 + 专辑 + 时长 + 红心」，
//! 改列宽或改悬停权重都要同步改两遍。现在只留这一份，
//! 调用方只负责算出 y / 行高 / 序号 / 四个列锚点。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::render::gfx::{ellipsize, fill_round, glyph_heart, text_center_y, text_right_center_y,
                          GdipCreatePen1, GdipDeletePen, GdipDrawLine};
use crate::theme::{c_accent, c_dim, c_faint, c_mute, c_text2, g_accent, g_dim, hov, th};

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
}

/// 一行歌曲的全部可变信息。列锚点来自 `Layout::cols()`，行高由调用方给：
/// 歌曲表里有 34px 的歌手分组标题行，搜索结果恒为 `ROW_H`。
pub(crate) struct TrackRow<'a> {
    pub(crate) track: &'a Track,
    /// 行顶（内容坐标，未减滚动）
    pub(crate) y: f32,
    pub(crate) h: f32,
    /// 显示序号：歌曲表按曲库顺序累加，搜索结果用下标 +1
    pub(crate) no: usize,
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
}

pub(crate) unsafe fn track_row(g: *mut c_void, hdc: HDC, r: &TrackRow) {
    let (tx, ax, alx, right) = r.cols;
    row_backdrop(g, r.x0, r.y, r.w, r.h, r.cur, r.held, r.picked, r.hover);

    let mid = (r.y + r.h * 0.5) as i32;
    // 当前曲的序号位置换成一颗 accent 圆点：比反色数字轻，也不抢标题
    if r.cur {
        fill_round(g, r.x0 + 14.0, (mid - 3) as f32, 6.0, 6.0, 3.0, g_accent());
    } else {
        text_center_y(hdc, &format!("{}", r.no), r.x0 + 14.0, mid as f32, c_faint(), 11, 400);
    }

    let t = r.track;
    let weight = if r.cur { 600 } else { 400 };
    let title = ellipsize(hdc, &t.title, 13, weight, ((ax - tx - 12.0) as i32).max(24));
    text_center_y(hdc, &title, tx, mid as f32,
                  if r.cur { c_accent() } else { c_text2() }, 13, weight);

    let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
    let artist = ellipsize(hdc, &artist, 11, 400, ((alx - ax - 12.0) as i32).max(24));
    text_center_y(hdc, &artist, ax, mid as f32,
                  if r.cur { c_dim() } else { c_mute() }, 11, 400);

    let album = if t.album.is_empty() { "未知专辑".to_string() } else { t.album.clone() };
    let album = ellipsize(hdc, &album, 11, 400, ((right - alx - 100.0) as i32).max(24));
    text_center_y(hdc, &album, alx, mid as f32, c_mute(), 11, 400);

    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    text_right_center_y(hdc, &dur, right, mid as f32,
                        if r.cur { c_accent() } else { c_mute() }, 11, 400);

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
