//! 搜索结果页：库头（标题 + 播放全部）、结果行、滚动条。
//!
//! 从 `content.rs` 拆出：它只依赖通用绘制原语与 `list::track_row`，
//! 不参与列表/宫格的行模型逻辑，独立成文件后调这一页不必翻 1300 行。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::Layout;
use crate::render::gfx::{clip_end, ellipsize, fill_rect_gdi, text, text_center_y};
use crate::state::{State, View};
use crate::theme::{c_mute, c_page, c_text};
use crate::ui::content::{draw_play_all, draw_table_header};
use crate::ui::list::{track_row, RowIcon, TrackRow};
use crate::ui::scroll;
use crate::ui::Hit;

pub(crate) unsafe fn draw_search(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let res = s.search_results();
    let title = format!("搜索 \u{201c}{}\u{201d}", s.search_query);
    let sub = if res.is_empty() {
        "没有匹配的歌曲  ·  换个关键词试试".to_string()
    } else {
        format!("{} 个结果  ·  跨全部文件夹", res.len())
    };
    // 标题既不能压到右侧的视图切换按钮，也不能长过原来的 164px 上限
    let title_max = ((l.toggle_btn().left as f32 - l.main_x - 16.0).clamp(80.0, 164.0)) as i32;
    let title = ellipsize(hdc, &title, 22, 700, title_max.max(80));
    // 副标题排在「播放全部」胶囊右侧（与 draw_library_header 同一规则）
    let sub = ellipsize(hdc, &sub, 11, 400, l.head_sub_max() as i32);
    text(hdc, &title, (l.main_x + 4.0) as i32,
         (l.main_y + crate::layout::HEAD_TITLE_TOP) as i32, c_text(), 22, 700);
    text_center_y(hdc, &sub, l.head_sub_left(),
                  l.main_y + crate::layout::HEAD_ROW_TOP + crate::layout::HEAD_ROW_H * 0.5,
                  c_mute(), 11, 400);
    draw_play_all(g, hdc, s, l);

    let (tx, ax, alx, right) = l.cols();
    let top = l.list_top(View::Library);
    let view_h = l.list_view_h(View::Library);
    let hdr = l.table_top(View::Library);

    if res.is_empty() {
        draw_table_header(hdc, hdr, tx, ax, alx, right);
        return;
    }

    let content = res.len() as f32 * l.row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll).round();
    let x0 = l.main_x + 4.0;
    // 行高亮只画到 A-Z 栏左侧，别让色块压在字母上
    let w = l.content_right() + 6.0 - x0;

    let clip = scroll::main_clip(g, hdc, l, top, view_h);
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= res.len() {
            break;
        }
        let ti = res[i];
        let y = top + i as f32 * l.row_h - scroll;
        track_row(g, hdc, &TrackRow {
            track: &s.tracks[ti],
            y,
            h: l.row_h,
            cols: (tx, ax, alx, right),
            x0, w,
            cur: Some(ti) == s.current,
            hover: s.hover_row == Some(i),
            picked: s.selected == Some(ti) || s.sel.contains(&ti),
            held: s.pressed_row == Some(i),
            liked: s.is_liked(ti),
            icon: RowIcon::Heart,
            cover: s.covers.get(&s.tracks[ti].album_idx),
        });
    }
    clip_end(g, hdc, clip);
    fill_rect_gdi(hdc, l.main_x as i32 - 4, (hdr - 6.0) as i32,
                  l.main_w as i32 + 8, 46, c_page());
    draw_table_header(hdc, hdr, tx, ax, alx, right);
    scroll::bar(g, l, top, view_h, scroll, max_scroll, content, s.scroll_fade);
}

pub(crate) fn hit_search(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // search results own the main area whenever a query is applied
    if !s.search_query.is_empty() {
        let n = s.search_results().len();
        let top = l.list_top(View::Library);
        let max = (n as f32 * l.row_h - l.list_view_h(View::Library)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max).round();
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let i = ((y - top + scroll) / l.row_h).floor();
            if i >= 0.0 && (i as usize) < n {
                h.row = Some(i as usize);
                let (_, _, _, right) = l.cols();
                if (x - (right - 52.0)).abs() < 15.0 {
                    h.heart = Some(i as usize);
                }
            }
        }
        return true;
    }
    false
}
