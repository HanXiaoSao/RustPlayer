//! 歌单：总览页（网格风格列表）+ 详情页 + 添加歌曲页。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{Layout, CARD_ROW_H, ROW_H};
use crate::render::gfx::{
    clip_end, draw_icon, fill_round, label, text_center_y,
};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, c_text2, g_accent, g_hover_bg, g_mute, g_panel2, ga, th,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::{scroll, widgets};

/// 歌单总览页。
pub(crate) unsafe fn draw_playlists(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let x = l.content_left();
    let top = l.view_top();
    let n = s.cfg.playlists.len();

    label(hdc, "歌单", x, top + 34.0, 200.0, c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("{} 个歌单", n), x + 70.0, top + 36.0, 200.0, c_mute(), F_LG, W_REG);

    let nb = l.pl_new_btn();
    widgets::button(g, hdc, nb, widgets::ButtonKind::Primary, "新建歌单",
                    Some(Icon::Plus), s.hover_btn == ids::PL_NEW, s.pressed_btn == ids::PL_NEW);

    if n == 0 {
        crate::ui::content::draw_empty_state(g, hdc, s, l, "还没有歌单",
            "点右上角「新建歌单」，再把喜欢的歌加进来", false);
        return;
    }

    let rows_top = l.pl_rows_top();
    let view_h = l.pl_view_h();
    let max_scroll = l.pl_max_scroll(n);
    let sc = s.scroll_list.clamp(0.0, max_scroll).round();
    let clip = scroll::main_clip(g, hdc, l, rows_top, view_h);
    let rh = l.pl_row_h();
    for i in 0..n {
        let mut r = l.pl_row(i);
        r.top -= sc as i32;
        r.bottom -= sc as i32;
        if (r.top as f32) > rows_top + view_h { break; }
        if (r.bottom as f32) < rows_top { continue; }
        let hot = s.hover_pl == Some(i);
        widgets::row_bg(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                        rh, hot, false, false);
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let ix = r.left as f32 + 26.0;
        fill_round(g, ix - 18.0, cy - 18.0, 36.0, 36.0, R_MD, g_panel2());
        draw_icon(g, hdc, Icon::Playlist, ix, cy, 18.0,
                  if hot { g_accent() } else { g_mute() });
        label(hdc, &s.cfg.playlists[i].name, r.left as f32 + 56.0, cy,
              (r.right - r.left - 180) as f32, c_text(), F_MD, W_SEMI);
        label(hdc, &format!("{} 首", s.cfg.playlists[i].tracks.len()),
              r.left as f32 + 56.0, cy + 18.0, 120.0, c_mute(), F_XS, W_REG);
        // 行尾箭头
        draw_icon(g, hdc, Icon::ChevronRight, r.right as f32 - 18.0, cy, 14.0, g_mute());
        // 悬停删除键
        if hot {
            let mut d = l.pl_delete_btn(i);
            d.top -= sc as i32;
            d.bottom -= sc as i32;
            let dh = s.hover_btn == ids::PL_DELETE;
            if dh {
                fill_round(g, d.left as f32, d.top as f32, 26.0, 26.0, R_MD, g_hover_bg());
            }
            draw_icon(g, hdc, Icon::Trash, (d.left + d.right) as f32 * 0.5,
                      (d.top + d.bottom) as f32 * 0.5, 15.0, g_mute());
        }
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, rows_top, view_h, sc, max_scroll, n as f32 * rh,
                s.scroll_fade, s.scroll_hover);
}

/// 歌单详情 / 添加页。
pub(crate) unsafe fn draw_playlist_detail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let (pi, adding) = match s.view {
        View::Playlist(pi) => (pi, false),
        View::PlaylistAdd(pi) => (pi, true),
        _ => return,
    };
    let name = s.playlist_name(pi).to_string();
    let x = l.content_left();
    let top = l.view_top();

    label(hdc, if adding { "添加歌曲" } else { &name }, x, top + 34.0, 360.0,
          c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("{} 首 · 顺序就是播放顺序", s.order.len()),
          x, top + 58.0, 360.0, c_mute(), F_SM, W_REG);

    if adding {
        let b = l.pl_done_btn();
        widgets::button(g, hdc, b, widgets::ButtonKind::Primary, "完成", None,
                        s.hover_btn == ids::PL_DONE, s.pressed_btn == ids::PL_DONE);
    } else {
        let b = l.pl_play_all_btn();
        widgets::button(g, hdc, b, widgets::ButtonKind::Primary, "播放全部",
                        Some(Icon::Play), s.hover_btn == ids::PL_PLAY_ALL,
                        s.pressed_btn == ids::PL_PLAY_ALL);
        let a = l.pl_add_btn();
        widgets::button(g, hdc, a, widgets::ButtonKind::Secondary, "添加歌曲", None,
                        s.hover_btn == ids::PL_ADD, s.pressed_btn == ids::PL_ADD);
        let r = l.pl_rename_btn();
        widgets::button(g, hdc, r, widgets::ButtonKind::Secondary, "重命名", None,
                        s.hover_btn == ids::PL_RENAME, s.pressed_btn == ids::PL_RENAME);
    }

    let table_top = l.table_top(s.view);
    let view_h = l.list_view_h(s.view);
    crate::ui::library::draw_song_table(g, hdc, s, l, table_top, view_h, ROW_H,
        &s.order, !adding, if adding { "曲库是空的" } else { "歌单还是空的" });
    let _ = (CARD_ROW_H, c_text2, ga, th, text_center_y, clip_end);
}
