//! 歌手总览页：一行一位歌手，点进去看这位歌手名下的歌。
//!
//! 从 `content.rs` 拆出。行的位置复用歌单那套 56px 行表（`pl_row*`），
//! 因为两边都是"名字 + 计数"的单行列表。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::Layout;
use crate::render::gfx::{clip_end, ellipsize, fill_round, text, text_center_y, text_w};
use crate::state::State;
use crate::theme::{c_dim, c_faint, c_mute, c_text, c_text2, hov, th};
use crate::ui::content::draw_empty_state;
use crate::ui::scroll;

pub(crate) unsafe fn draw_artists(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let n = s.artists.len();
    let title = ellipsize(hdc, "歌手", 22, 700, 240);
    text(hdc, &title, (l.main_x + 4.0) as i32,
         (l.main_y + crate::layout::HEAD_TITLE_TOP) as i32, c_text(), 22, 700);
    let sub = format!("{} 位歌手", n);
    text_center_y(hdc, &sub, l.main_x + 4.0,
                  l.main_y + crate::layout::HEAD_ROW_TOP + crate::layout::HEAD_ROW_H * 0.5,
                  c_mute(), 11, 400);

    if n == 0 {
        draw_empty_state(g, hdc, s, l, "曲库里没有歌手信息",
                         "点左下角「设置」添加带歌手标签的音乐文件夹", false);
        return;
    }
    let top = l.pl_rows_top();
    let view_h = l.pl_view_h();
    let max_scroll = l.pl_max_scroll(n);
    let sc = s.scroll_list.clamp(0.0, max_scroll);
    let clip = scroll::main_clip(g, hdc, l, top, view_h);
    let mut i = (sc / l.pl_row_h()) as usize;
    while i < n {
        let mut r = l.pl_row(i);
        r.top -= sc as i32;
        r.bottom -= sc as i32;
        if r.top as f32 > top + view_h { break; }
        let hot = s.hover_row == Some(i);
        if hot {
            fill_round(g, r.left as f32, (r.top + 3) as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top - 6) as f32, 10.0, hov(th().hover_a));
        }
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let ix = r.left as f32 + 26.0;
        // 头像位：一个圆底盘 + 首字母，和歌单的"三条横线"图标区分开
        fill_round(g, ix - 15.0, cy - 15.0, 30.0, 30.0, 15.0, hov(th().chip_a));
        let init = s.artists[i].0.chars().next().map(|c| c.to_string()).unwrap_or_default();
        if !init.is_empty() {
            text_center_y(hdc, &init, ix - text_w(hdc, &init, 12, 600) as f32 * 0.5, cy,
                          if hot { c_text() } else { c_dim() }, 12, 600);
        }
        let name = ellipsize(hdc, &s.artists[i].0, 13, 600,
                             (r.right - r.left - 150).max(60));
        text_center_y(hdc, &name, r.left as f32 + 52.0, cy,
                      if hot { c_text() } else { c_text2() }, 13, 600);
        let cnt = format!("{} 首", s.artists[i].1);
        let cw = text_w(hdc, &cnt, 10, 400) as f32;
        text_center_y(hdc, &cnt, (r.right as f32) - 20.0 - cw, cy, c_faint(), 10, 400);
        i += 1;
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, top, view_h, sc, max_scroll, n as f32 * l.pl_row_h(), s.scroll_fade);
}
