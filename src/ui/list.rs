//! 歌曲行唯一绘制出口：歌曲表、搜索结果、歌单、详情页共用。
//!
//! 设计稿风格：左侧序号 + 34px 渐变封面，标题加粗，当前曲强调色 + 左侧 3px 竖条。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::flac::Track;
use crate::render::gfx::{
    draw_icon, fill_round_grad, label, label_right, text_center_y, text_w,
};
use crate::theme::scale::*;
use crate::theme::{c_mute, c_text, g_text};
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
}

pub(crate) unsafe fn track_row(g: *mut c_void, hdc: HDC, r: &TrackRow) {
    let (tx, ax, alx, right) = r.cols;
    // 行底（让出右侧给 A-Z / 滚动条）
    if r.hover || r.picked || r.held || r.cur {
        widgets::row_bg(g, r.x0, r.y, r.w - 20.0, r.h, r.hover, r.picked || r.cur, r.held);
    }
    let cy = r.y + r.h * 0.5;

    // 当前曲：左侧 3px 强调竖条 + 标题强调色
    if r.cur {
        widgets::playing_bar(g, r.x0 + 2.0, cy);
    }

    // 序号
    if r.index > 0 {
        let n = r.index.to_string();
        let nw = text_w(hdc, &n, F_XS, W_REG) as f32;
        text_center_y(hdc, &n, r.x0 + 18.0 - nw * 0.5, cy,
                      if r.cur { crate::theme::c_accent() } else { c_mute() },
                      F_XS, if r.cur { W_BOLD } else { W_REG });
    }

    // 34px 封面（渐变占位）
    let cs = 34.0;
    let cx0 = tx;
    let (cg1, cg2) = crate::theme::cover_grad(r.index as usize);
    fill_round_grad(g, cx0, cy - cs * 0.5, cs, cs, 5.0, cg1, cg2);

    let t = r.track;
    let title_x = tx + 44.0;
    let title_max = (ax - title_x - 8.0).max(40.0);
    label(hdc, &t.title, title_x, cy, title_max,
          if r.cur { crate::theme::c_accent() } else { c_text() },
          F_SM, W_SEMI);
    label(hdc, if t.artist.is_empty() { "—" } else { &t.artist }, ax, cy,
          (alx - ax - 10.0).max(20.0), c_mute(), F_XS, W_REG);
    label(hdc, if t.album.is_empty() { "—" } else { &t.album }, alx, cy,
          (right - alx - 70.0).max(20.0), c_mute(), F_XS, W_REG);
    let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
    label_right(hdc, &dur, right, cy, 56.0, c_mute(), F_XS, W_REG);

    // 行尾图标
    let hcx = right - 20.0;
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
