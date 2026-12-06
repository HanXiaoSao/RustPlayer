//! 歌曲行的唯一绘制出口：歌曲表与搜索结果共用。
//!
//! 行高 56；左侧「序号 40 + 封面 40（r4）」两列，右侧三列文字（歌名 / 歌手 / 专辑）
//! 与时长。层级只有两级：悬停底（hover_bg）与选中底（sel_bg），当前曲额外一条 3px 竖条。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::render::gfx::{
    fill_round, label, label_right, text_center_y, text_w,
    GdipCreatePen1, GdipDeletePen, GdipDrawLine,
};
use crate::theme::scale::{F_SM, F_XS, W_MED, W_REG, W_SEMI};
use crate::theme::{c_faint, c_mute, c_text, g_hover_bg, g_sel_bg, g_text, ga, th};

/// 行尾图标：同一个位置、同一份命中，语义由视图决定。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowIcon {
    None,
    Remove,
    Add,
    Check,
}

/// 列表行底色：选中 > 按下 > 悬停；当前曲不铺底，只靠标题加重与左侧竖条。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn row_backdrop(g: *mut c_void, x: f32, y: f32, w: f32, row_h: f32,
                                  held: bool, picked: bool, hover: bool) {
    let fill = if held || picked { g_sel_bg() }
               else if hover { g_hover_bg() }
               else { return };
    // 满行高、不内缩：以前上下各 2px 的留白，看着像"每行都悬空"
    fill_round(g, x, y, w, row_h, 4.0, fill);
}

/// 一行歌曲的全部可变信息。
pub(crate) struct TrackRow<'a> {
    pub(crate) track: &'a Track,
    pub(crate) y: f32,
    pub(crate) h: f32,
    /// (标题, 歌手, 专辑, 内容右边界)
    pub(crate) cols: (f32, f32, f32, f32),
    pub(crate) x0: f32,
    pub(crate) w: f32,
    pub(crate) cur: bool,
    pub(crate) hover: bool,
    pub(crate) picked: bool,
    pub(crate) held: bool,
    pub(crate) icon: RowIcon,
    /// 行首序号（1 起）。0 = 不画。
    pub(crate) index: u32,
    /// 40px 行封面（专辑缩略图）；None 时画一块同色占位。
    pub(crate) thumb: Option<&'a crate::render::cover::Cover>,
}

pub(crate) unsafe fn track_row(g: *mut c_void, hdc: HDC, r: &TrackRow) {
    let (tx, ax, alx, right) = r.cols;
    // 让出右侧 24px：悬停底色不该横穿 A-Z 字母和滚动条
    row_backdrop(g, r.x0, r.y, r.w - 44.0, r.h, r.held, r.picked, r.hover);

    let mid = r.y + r.h * 0.5;
    let cy = mid;

    // 序号列：固定 40 宽，12px 极淡灰居中
    if r.index > 0 {
        let n = r.index.to_string();
        let nw = text_w(hdc, &n, F_XS, W_REG) as f32;
        text_center_y(hdc, &n, r.x0 + 20.0 - nw * 0.5, cy, c_faint(), F_XS, W_REG);
    }

    // 行封面：40×40、r4，位置在序号之后
    let cs = 40.0;
    let cx0 = r.x0 + 40.0;
    let cy0 = cy - cs * 0.5;
    // 没有内嵌封面就留空：画占位块在浅色下几乎不可见、在深色下却是一块
    // 比行底还亮的灰方块，两套主题的观感直接分叉。
    if let Some(c) = r.thumb {
        c.paint(g, cx0, cy0, cs, 4.0);
    }

    // 当前曲：最左 3px 竖条 + 标题加重
    if r.cur {
        fill_round(g, r.x0 + 2.0, cy - 9.0, 3.0, 18.0, 1.5, ga(255, th().text));
    }

    let t = r.track;
    // 歌名 14：深黑；当前曲加粗
    label(hdc, &t.title, tx, cy, ax - tx - 12.0, c_text(), F_MD_ROW,
          if r.cur { W_SEMI } else { W_MED });
    // 歌手 / 专辑 12：中灰
    label(hdc, if t.artist.is_empty() { "—" } else { &t.artist }, ax, cy,
          alx - ax - 12.0, c_mute(), F_SM, W_REG);
    label(hdc, if t.album.is_empty() { "—" } else { &t.album }, alx, cy,
          right - alx - 96.0, c_mute(), F_SM, W_REG);
    // 时长 12：极淡
    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    label_right(hdc, &dur, right, cy, 60.0, c_faint(), F_SM, W_REG);

    // 行尾图标（歌单移出 / 加入 / 已加入）
    let hcx = right - 52.0;
    match r.icon {
        RowIcon::None => {}
        RowIcon::Remove => {
            if r.hover {
                let col = if r.cur { g_text() } else { ga(255, th().mute) };
                stroke_cross(g, hcx, cy, 4.6, col);
            }
        }
        RowIcon::Add => {
            let col = if r.hover { g_text() } else { ga(255, th().mute) };
            stroke_plus(g, hcx, cy, 5.0, col);
        }
        RowIcon::Check => stroke_check(g, hcx, cy, ga(255, th().text)),
    }
    // 行分隔：极淡 1px，滚起来才有"表格"的秩序感
    fill_round(g, r.x0 + 2.0, r.y + r.h - 1.0, r.w - 4.0, 1.0, 0.0, ga(90, th().line));
}

/// 歌名固定 14px（行高 56 的黄金比例），放在这里避免每行重复算。
const F_MD_ROW: i32 = 14;

unsafe fn stroke_cross(g: *mut c_void, cx: f32, cy: f32, r: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.5, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - r, cy - r, cx + r, cy + r);
        GdipDrawLine(g, pen, cx - r, cy + r, cx + r, cy - r);
        GdipDeletePen(pen);
    }
}

unsafe fn stroke_plus(g: *mut c_void, cx: f32, cy: f32, r: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.5, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - r, cy, cx + r, cy);
        GdipDrawLine(g, pen, cx, cy - r, cx, cy + r);
        GdipDeletePen(pen);
    }
}

unsafe fn stroke_check(g: *mut c_void, cx: f32, cy: f32, col: u32) {
    let mut pen: *mut c_void = std::ptr::null_mut();
    if GdipCreatePen1(col, 1.5, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx - 5.0, cy, cx - 1.0, cy + 4.0);
        GdipDrawLine(g, pen, cx - 1.0, cy + 4.0, cx + 5.0, cy - 4.0);
        GdipDeletePen(pen);
    }
}
