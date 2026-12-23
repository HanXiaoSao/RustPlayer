//! 歌单：总览页（网格风格列表）+ 详情页 + 添加歌曲页。
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HWND};
use winapi::um::winuser::GetFocus;

use crate::layout::{Layout, list_row_h};
use crate::render::gfx::{
    clip_end, draw_icon, fill_round, label,
};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, g_accent, g_hover_bg, g_line, g_mute, g_on_accent,
    g_panel, g_playlist_tone, g_text2,
};use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::{scroll, widgets};

/// 总时长：秒 → 「N 小时 M 分」/「M 分 S 秒」
fn fmt_span(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h} 小时 {m} 分")
    } else if m > 0 {
        format!("{m} 分 {s} 秒")
    } else {
        format!("{s} 秒")
    }
}

/// 歌单总览页。
pub(crate) unsafe fn draw_playlists(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let x = l.content_left();
    let n = s.cfg.playlists.len();

    widgets::title_with_meta(hdc, x, l.grid_title_y(), "歌单", &format!("{} 个歌单", n), l.content_w());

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
        // 歌单主题色封面块 + 图标
        let pl = &s.cfg.playlists[i];
        fill_round(g, ix - 18.0, cy - 18.0, 36.0, 36.0, R_MD, g_playlist_tone(pl.tone));
        draw_icon(g, hdc, Icon::Playlist, ix, cy, 18.0, g_on_accent());
        label(hdc, &pl.name, r.left as f32 + 56.0, cy,
              (r.right - r.left - 180) as f32, c_text(), F_MD, W_SEMI);
        label(hdc, &format!("{} 首", pl.tracks.len()),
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
    let tone = s.cfg.playlists.get(pi).map(|p| p.tone).unwrap_or(0);
    let total = s.cfg.playlists.get(pi).map(|p| p.tracks.len()).unwrap_or(0);

    // 标题左侧主题色竖条
    let title_cy = l.grid_title_y();
    fill_round(g, x - 12.0, title_cy - 12.0, 4.0, 24.0, 2.0, g_playlist_tone(tone));
    label(hdc, if adding { "添加歌曲" } else { &name }, x, title_cy, 360.0,
          c_text(), F_4XL, W_BOLD);
    if adding {
        label(hdc, &format!("{} 首 · 点行尾添加 / 移出", s.order.len()),
              x, title_cy + 30.0, 420.0, c_mute(), F_SM, W_REG);
    } else {
        let filtering = !s.pl_filter.trim().is_empty();
        let stat = if filtering {
            format!("筛选 {} / {} 首 · 总时长 {}", s.order.len(), total,
                    fmt_span(s.playlist_visible_secs()))
        } else {
            format!("{} 首 · 总时长 {}", s.order.len(),
                    fmt_span(s.playlist_visible_secs()))
        };
        label(hdc, &stat, x, title_cy + 30.0, 520.0, c_mute(), F_SM, W_REG);
    }

    if adding {
        let b = l.pl_done_btn();
        widgets::button(g, hdc, b, widgets::ButtonKind::Primary, "完成", None,
                        s.hover_btn == ids::PL_DONE, s.pressed_btn == ids::PL_DONE);
    } else {
        let b = l.pl_play_all_btn();
        widgets::button(g, hdc, b, widgets::ButtonKind::Primary, "播放全部",
                        Some(Icon::Play), s.hover_btn == ids::PL_PLAY_ALL,
                        s.pressed_btn == ids::PL_PLAY_ALL);
        let sh = l.pl_shuffle_btn();
        widgets::button(g, hdc, sh, widgets::ButtonKind::Secondary, "随机播放",
                        Some(Icon::Shuffle), s.hover_btn == ids::PL_SHUFFLE,
                        s.pressed_btn == ids::PL_SHUFFLE);
        let a = l.pl_add_btn();
        widgets::button(g, hdc, a, widgets::ButtonKind::Secondary, "添加歌曲", None,
                        s.hover_btn == ids::PL_ADD, s.pressed_btn == ids::PL_ADD);
        let r = l.pl_rename_btn();
        widgets::button(g, hdc, r, widgets::ButtonKind::Secondary, "重命名", None,
                        s.hover_btn == ids::PL_RENAME, s.pressed_btn == ids::PL_RENAME);

        // 页内筛选输入框底：原生 EDIT 画上面，这里画胶囊与聚焦描边
        let fb = l.pl_filter_box();
        let (fx, fy) = (fb.left as f32, fb.top as f32);
        let (fw, fh) = ((fb.right - fb.left) as f32, (fb.bottom - fb.top) as f32);
        let editing = crate::search_edit::PL_EDIT_HWND != 0
            && GetFocus() == crate::search_edit::PL_EDIT_HWND as HWND;
        fill_round(g, fx, fy, fw, fh, R_MD, g_panel());
        widgets::stroke_round(g, fx, fy, fw, fh, R_MD,
                              if editing { g_accent() } else { g_line() });
    }

    let table_top = l.table_top(s.view);
    let view_h = l.list_view_h(s.view);
    let filtering = !adding && !s.pl_filter.trim().is_empty();
    let empty = if adding { "曲库是空的" }
                else if filtering { "没有匹配的歌曲" }
                else { "歌单还是空的" };
    crate::ui::library::draw_song_table(g, hdc, s, l, table_top, view_h, list_row_h(),
        &s.order, !adding, empty);
    let _ = g_text2;
}
