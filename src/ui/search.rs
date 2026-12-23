//! 搜索结果页：库头 + 结果行。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::Layout;
use crate::render::gfx::{clip_end, label};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{c_mute, c_text};
use crate::ui::content::{draw_header_controls, draw_table_header_g};
use crate::ui::list::{track_row, RowIcon, TrackRow};
use crate::ui::scroll;
use crate::ui::Hit;

pub(crate) unsafe fn draw_search(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let res = s.search_results();
    let title = format!("“{}” 的搜索结果", s.search_query);
    let sub = if res.is_empty() {
        "没有匹配的歌曲  ·  换个关键词试试".to_string()
    } else {
        format!("{} 个结果  ·  跨全部文件夹", res.len())
    };
    let x = l.content_left();
    let top = l.view_top();
    label(hdc, &title, x, top + crate::layout::PAD_TOP + 17.0, l.content_w() - 140.0,
          c_text(), F_4XL, W_BOLD);
    label(hdc, &sub, x, top + crate::layout::PAD_TOP + 47.0, 400.0, c_mute(), F_SM, W_REG);
    draw_header_controls(g, hdc, s, l);

    let (tx, ax, alx, right) = l.cols();
    let table_top = l.table_top(View::AllSongs);
    let list_top = table_top + crate::layout::THEAD_H;
    let view_h = (l.main_y + l.main_h - 12.0 - list_top).max(0.0);
    draw_table_header_g(g, hdc, table_top, tx, ax, alx, right);

    if res.is_empty() { return; }

    let content = res.len() as f32 * l.row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll).round();
    let x0 = l.content_left();
    let w = l.content_w();

    let clip = scroll::main_clip(g, hdc, l, list_top, view_h);
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= res.len() { break; }
        let ti = res[i];
        let Some(track) = s.tracks.get(ti) else { continue };
        let y = list_top + i as f32 * l.row_h - scroll;
        track_row(g, hdc, &TrackRow {
            track, y, h: l.row_h,
            cols: (tx, ax, alx, right),
            x0, w,
            cur: Some(ti) == s.current,
            hover: s.hover_row == Some(i),
            picked: s.selected == Some(ti) || s.sel.contains(&ti),
            held: s.pressed_row == Some(i),
            icon: RowIcon::None,
            index: i as u32 + 1,
            cover: s.track_cover(ti).map(|c| (c.img, c.px)),
        });
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content,
                s.scroll_fade, s.scroll_hover);
}

pub(crate) fn hit_search(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if s.search_query.is_empty() { return false; }
    let n = s.search_results().len();
    let table_top = l.table_top(View::AllSongs);
    let top = table_top + crate::layout::THEAD_H;
    let view_h = (l.main_y + l.main_h - 12.0 - top).max(0.0);
    let max = (n as f32 * l.row_h - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max).round();
    if y >= top && y < l.main_y + l.main_h && x >= l.main_x && x < l.main_x + l.main_w {
        let i = ((y - top + scroll) / l.row_h).floor();
        if i >= 0.0 && (i as usize) < n {
            h.row = Some(i as usize);
        }
    }
    true
}
