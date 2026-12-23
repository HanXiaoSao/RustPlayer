//! 歌曲行唯一绘制出口：歌曲表、搜索结果、歌单、详情页共用。
//!
//! 设计稿风格：左侧序号 + 34px 渐变封面，标题加粗，当前曲强调色 + 左侧 3px 竖条。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::layout::{COL_DUR, COL_GAP, COL_IDX, COL_PAD};
use crate::render::gfx::{
    draw_icon, fill_round, fill_round_grad, label, label_right, text_center_y, text_w,
};
use crate::theme::scale::*;
use crate::theme::{c_mute, c_text, c_text2, g_text};
use crate::ui::icons::Icon;
use crate::ui::widgets;

/// 行尾图标：同一个位置、同一份命中，语义由视图决定。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowIcon {
    None,
    Remove,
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
    /// 专辑封面（图 + 源边长）；None 用渐变占位
    pub(crate) cover: Option<(*mut c_void, i32)>,
}

pub(crate) unsafe fn track_row(g: *mut c_void, hdc: HDC, r: &TrackRow) {
    let (tx, ax, alx, right) = r.cols;
    // 行底覆盖整行（设计稿 `.trow{padding:0 10px}` 的底铺满整个 grid）。
    // 曾经让出右侧 20px，结果是时长列被切在行底之外，播放中的行看着像断了。
    // 滚动条与 A-Z 栏直接叠在行底上，不需要为它们缩宽度。
    if r.hover || r.picked || r.held || r.cur {
        widgets::row_bg(g, r.x0, r.y, r.w, r.h, r.hover, r.picked || r.cur, r.held);
    }
    let cy = r.y + r.h * 0.5;

    // 当前曲：左侧 3px 强调竖条 + 标题强调色
    if r.cur {
        widgets::playing_bar(g, r.x0, cy);
    }

    // 序号（与表头 `#` 共用同一个列中心）；当前曲显示三根均衡器竖条
    if r.index > 0 {
        let num_cx = r.x0 + COL_PAD + COL_IDX * 0.5;
        if r.cur {
            // 设计稿 `.eq`：三根 2px 竖条、间距 2、底部对齐，静态近似（不逐帧空转）
            let base = cy + 6.0;
            for (dx, h) in [(-4.0f32, 6.0f32), (0.0, 12.0), (4.0, 8.0)] {
                fill_round(g, num_cx + dx - 1.0, base - h, 2.0, h, 1.0,
                           crate::theme::g_accent());
            }
        } else {
            let n = format!("{:02}", r.index);
            let nw = text_w(hdc, &n, F_XS, W_REG) as f32;
            text_center_y(hdc, &n, num_cx - nw * 0.5, cy, c_mute(), F_XS, W_REG);
        }
    }

    // 34px 封面：有专辑封面图就画实图，否则用渐变占位
    let cs = 34.0;
    let cx0 = tx;
    let drew_cover = match r.cover {
        Some((img, px)) if !img.is_null() => {
            let ring = crate::theme::g_row_surface(r.hover, r.picked || r.cur, r.held);
            crate::render::gfx::draw_cover_on(g, img, px, cx0, cy - cs * 0.5, cs, 5.0, ring);
            true
        }
        _ => false,
    };
    if !drew_cover {
        let (cg1, cg2) = crate::theme::cover_grad(r.index.saturating_sub(1) as usize);
        fill_round_grad(g, cx0, cy - cs * 0.5, cs, cs, 5.0, cg1, cg2);
    }

    let t = r.track;
    // 设计稿 `.trow .name{gap:10px}`：封面 34 + 10 = 歌名起点
    let title_x = tx + 44.0;
    let title_max = (ax - COL_GAP - title_x).max(40.0);
    label(hdc, &t.title, title_x, cy, title_max,
          if r.cur { crate::theme::c_accent() } else { c_text() },
          F_SM, W_SEMI);
    label(hdc, if t.artist.is_empty() { "—" } else { &t.artist }, ax, cy,
          (alx - ax - COL_GAP).max(20.0), c_text2(), F_XS, W_REG);
    // 专辑列右缘 = 时长列左缘 - gap
    let album_right = right - COL_DUR - COL_GAP;
    label(hdc, if t.album.is_empty() { "—" } else { &t.album }, alx, cy,
          (album_right - alx).max(20.0), c_text2(), F_XS, W_REG);
    // 行尾有移除图标时，时长整体左让一列，避免图标压在时间上
    let has_icon = matches!(r.icon, RowIcon::Remove);
    let dur_right = if has_icon { right - 24.0 } else { right };
    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    label_right(hdc, &dur, dur_right, cy, COL_DUR, c_mute(), F_XS, W_REG);

    // 行尾图标：贴内容右缘内 8px，与时长不重叠
    let hcx = right - 8.0;
    match r.icon {
        RowIcon::None => {}
        RowIcon::Remove => {
            if r.hover {
                draw_icon(g, hdc, Icon::Close, hcx, cy, 14.0, g_text());
            }
        }
    }
    // 底部分隔线（极淡）
}
