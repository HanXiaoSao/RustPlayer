//! 内容区：页面分派、库头、空态、A-Z 索引、命中。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect, rect_hit, Layout, ROW_H};
use crate::render::gfx::{draw_icon, fill_round, label, text_center_y};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{c_mute, c_text, g_dim, ga, th};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::{library, widgets, Hit};

pub(crate) use crate::ui::library::draw_table_header_g;
pub(crate) use crate::ui::playlists::draw_playlists;
pub(crate) use crate::ui::search::draw_search;
pub(crate) use crate::ui::settings::hit_settings;

/// 兼容旧调用：库头控制行只画「播放全部」。
pub(crate) unsafe fn draw_header_controls(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let pb = l.play_all_btn();
    widgets::button(g, hdc, pb, widgets::ButtonKind::Primary, "播放全部",
                    Some(Icon::Play), s.hover_btn == ids::PLAY_ALL,
                    s.pressed_btn == ids::PLAY_ALL);
}


/// 主内容区派发。
pub(crate) unsafe fn draw_main(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.search_query.is_empty() {
        draw_search(g, hdc, s, l);
        crate::ui::selbar::draw(g, hdc, s, l);
        return;
    }
    match s.view {
        View::Settings => crate::ui::settings::draw_settings(g, hdc, s, l),
        View::Playlists => draw_playlists(g, hdc, s, l),
        View::Artists => library::draw_artists(g, hdc, s, l),
        View::Albums => library::draw_albums(g, hdc, s, l),
        View::Artist(ai) => library::draw_artist_detail(g, hdc, s, l, ai),
        View::Album(ai) => library::draw_album_detail(g, hdc, s, l, ai),
        View::AllSongs => draw_all_songs(g, hdc, s, l),
        View::Library => library::draw_home(g, hdc, s, l),
        View::Queue => crate::ui::queue::draw_page(g, hdc, s, l),
        View::Playlist(_) | View::PlaylistAdd(_) => draw_playlist_detail(g, hdc, s, l),
    }
    crate::ui::selbar::draw(g, hdc, s, l);
}

/// 歌单页头 / 曲目分发（lib::draw_song_table 的薄封装）。
unsafe fn draw_playlist_detail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    crate::ui::playlists::draw_playlist_detail(g, hdc, s, l);
}

/// 全部歌曲页：标题 + 播放全部 + 歌曲表。
unsafe fn draw_all_songs(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let x = l.content_left();
    let top = l.view_top();

    label(hdc, "全部歌曲", x, top + 34.0, 200.0, c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("{} 首歌", s.alive_count()), x + 110.0, top + 36.0,
          200.0, c_mute(), F_LG, W_REG);

    // 播放全部
    let pb = l.play_all_btn();
    widgets::button(g, hdc, pb, widgets::ButtonKind::Primary, "播放全部",
                    Some(Icon::Play), s.hover_btn == ids::PLAY_ALL,
                    s.pressed_btn == ids::PLAY_ALL);

    let table_top = l.table_top(View::AllSongs);
    let view_h = l.list_view_h(View::AllSongs);
    library::draw_song_table(g, hdc, s, l, table_top, view_h, ROW_H,
        &s.order, false, "还没有音乐，点左下角「设置」添加文件夹");
    draw_az_rail(g, hdc, s, l, View::AllSongs);
    draw_locate(g, hdc, s, l);
}

/// 空态：图标 + 结论 + 下一步。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_empty_state(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
                                      title: &str, hint: &str, show_add: bool) {
    let mid = l.main_y + l.main_h * 0.5;
    let cx = l.main_x + l.main_w * 0.5;
    fill_round(g, cx - 34.0, mid - 126.0, 68.0, 68.0, 34.0, ga(th().chip_a, th().t1));
    draw_icon(g, hdc, Icon::Music, cx, mid - 92.0, 28.0, g_dim());
    let tw = crate::render::gfx::text_w(hdc, title, F_3XL, W_SEMI) as f32;
    text_center_y(hdc, title, cx - tw * 0.5, mid - 46.0, c_text(), F_3XL, W_SEMI);
    let th = crate::render::gfx::text_w(hdc, hint, F_SM, W_REG) as f32;
    text_center_y(hdc, hint, cx - th * 0.5, mid - 18.0, c_mute(), F_SM, W_REG);
    if !show_add { return; }
    let b = l.empty_add_btn();
    widgets::button(g, hdc, b, widgets::ButtonKind::Primary, "添加音乐文件夹",
                    Some(Icon::Plus), s.hover_btn == ids::ADD_FOLDER,
                    s.pressed_btn == ids::ADD_FOLDER);
}


/// A-Z 索引栏。
pub(crate) const AZ_LETTERS: [&str; 27] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
    "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "#",
];

pub(crate) fn az_available(s: &State) -> [bool; 27] { s.az }

pub(crate) unsafe fn draw_az_rail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, view: View) {
    if matches!(view, View::Queue | View::Settings | View::Playlists
                    | View::Playlist(_) | View::PlaylistAdd(_) | View::Artists
                    | View::Albums | View::Artist(_) | View::Album(_)) {
        return;
    }
    let avail = az_available(s);
    let area = l.az_area(view);
    let n = AZ_LETTERS.len();
    let h = (area.bottom - area.top) as f32;
    if h < 120.0 { return; }
    let slot_h = h / n as f32;
    let size = if slot_h >= 15.0 { 11 } else if slot_h >= 12.0 { 10 } else { 9 };
    let step = if slot_h < 9.0 { 2 } else { 1 };
    let at = s.letter_at_scroll(l);
    let mut i = 0;
    while i < n {
        let slot = l.az_slot(area, i, n);
        let hot = s.hover_letter == Some(i) && avail[i];
        let current = at == Some(i) && avail[i];
        let col = if !avail[i] { c_mute() } else if hot || current { c_text() } else { c_mute() };
        let label_s = AZ_LETTERS[i];
        let weight = if hot { W_SEMI } else if current { W_MED } else { W_REG };
        let tw = crate::render::gfx::text_w(hdc, label_s, size, weight) as f32;
        text_center_y(hdc, label_s, (slot.left + slot.right) as f32 * 0.5 - tw * 0.5,
                      (slot.top + slot.bottom) as f32 * 0.5, col, size, weight);
        i += step;
    }
    let _ = g;
}

pub(crate) fn az_jump(s: &mut State, l: &Layout, idx: usize) {
    let target = AZ_LETTERS[idx].chars().next().unwrap_or('#');
    if s.view == View::Albums {
        let Some(slot) = s.album_order.iter().position(|&ai| s.album_letter(ai) == target) else {
            return;
        };
        let max = (s.album_order.len() as f32 * l.row_h
            - l.list_view_h(View::Albums)).max(0.0);
        s.jump_list(slot as f32 * l.row_h, max);
        return;
    }
    let Some(row) = s.row_of_letter(target) else { return };
    let max = (s.rows_h - l.list_view_h(s.view)).max(0.0);
    s.jump_list(s.row_top(row), max);
}

/// 右下角定位当前曲目（小按钮，悬浮出现）。
pub(crate) unsafe fn draw_locate(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if s.current.is_none() { return; }
    let b = l.locate_btn();
    let bx = b.left as f32;
    let by = b.top as f32;
    let hot = s.hover_btn == ids::LOCATE;
    let press = s.pressed_btn == ids::LOCATE;
    fill_round(g, bx, by, 34.0, 34.0, 17.0,
               if press { ga(200, th().accent) } else if hot { ga(255, th().accent) } else { ga(255, th().bar) });
    draw_icon(g, hdc, Icon::Locate, bx + 17.0, by + 17.0, 16.0,
              if hot { ga(255, th().on_accent) } else { g_dim() });
}

/// 定位当前播放：把当前行滚到视口中部。
pub(crate) fn locate_current(s: &mut State, l: &Layout) {
    let Some(cur) = s.current else { return };
    if let Some(row) = s.row_of_track(cur) {
        let view_h = l.list_view_h(s.view);
        let max = (s.rows_h - view_h).max(0.0);
        let target = s.row_top(row) - view_h * 0.5 + l.row_h * 0.5;
        s.jump_list(target, max);
        return;
    }
    if s.folder_filter.is_some() {
        s.set_folder_filter(None);
        locate_current(s, l);
    }
}

/// 工具栏命中（播放全部 / 网格切换 / 返回）
pub(crate) fn hit_toolbar(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.search_query.is_empty() { return false; }
    if s.view == View::Playlists {
        if rect_hit(&l.pl_new_btn(), x, y) { h.btn = ids::PL_NEW; return true; }
        return false;
    }
    if s.view == View::Library {
        let scroll = s.scroll_list.clamp(0.0, l.home_max_scroll(s.order.len())).round();
        let cy = l.home_section_cy() - scroll;
        let r = rect(l.content_left(), cy - 16.0, 180.0, 32.0);
        if rect_hit(&r, x, y) { h.btn = ids::ALL_SONGS_BTN; return true; }
    }
    if matches!(s.view, View::Playlist(_)) {
        for (r, id) in [(l.pl_play_all_btn(), ids::PL_PLAY_ALL),
                        (l.pl_add_btn(), ids::PL_ADD),
                        (l.pl_rename_btn(), ids::PL_RENAME)] {
            if rect_hit(&r, x, y) { h.btn = id; return true; }
        }
    }
    if matches!(s.view, View::PlaylistAdd(_)) && rect_hit(&l.pl_done_btn(), x, y) {
        h.btn = ids::PL_DONE;
        return true;
    }
    false
}

/// 播放全部命中
pub(crate) fn hit_mode(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.search_query.is_empty() {
        if s.has_visible() && rect_hit(&l.play_all_btn(), x, y) {
            h.btn = ids::PLAY_ALL;
            return true;
        }
        return false;
    }
    if s.view == View::Library {
        // 首页 Hero 上的两个按钮：暂停 / 播放、查看专辑
        let scroll = s.scroll_list.clamp(0.0, l.home_max_scroll(s.order.len())).round();
        let hy = l.hero_rect().top as f32 - scroll;
        let hx = l.content_left();
        if rect_hit(&rect(hx + 30.0, hy + 126.0, 104.0, 34.0), x, y) {
            h.btn = ids::HERO_PLAY;
            return true;
        }
        if rect_hit(&rect(hx + 144.0, hy + 126.0, 104.0, 34.0), x, y) {
            h.btn = ids::HERO_ALBUM;
            return true;
        }
        return false;
    }
    if matches!(s.view, View::Artist(_) | View::Album(_)) {
        if rect_hit(&l.detail_play_btn(), x, y) {
            h.btn = ids::PLAY_ALL;
            return true;
        }
        return false;
    }
    if s.view != View::AllSongs {
        return false;
    }
    if s.has_visible() && rect_hit(&l.play_all_btn(), x, y) {
        h.btn = ids::PLAY_ALL;
        return true;
    }
    false
}

pub(crate) fn hit_search(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    crate::ui::search::hit_search(s, l, x, y, h)
}

pub(crate) fn hit_az(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if matches!(s.view, View::Queue | View::Playlists | View::Playlist(_)
                    | View::PlaylistAdd(_) | View::Artists | View::Albums
                    | View::Artist(_) | View::Album(_) | View::Library) {
        return false;
    }
    let area = l.az_area(s.view);
    let h_px = (area.bottom - area.top) as f32;
    if h_px > 200.0 && x >= area.left as f32 - 3.0 && x <= area.right as f32
        && y >= area.top as f32 && y < area.bottom as f32 {
        let n = AZ_LETTERS.len();
        let i = (((y - area.top as f32) / (h_px / n as f32)) as usize).min(n - 1);
        if az_available(s)[i] { h.letter = Some(i); }
        return true;
    }
    false
}

pub(crate) fn hit_locate(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    if s.view == View::AllSongs && s.current.is_some() && rect_hit(&l.locate_btn(), x, y) {
        h.btn = ids::LOCATE;
    }
}

/// 当前页面的滚动上限：绘制、命中、滚轮共用同一份公式。
pub(crate) fn scroll_max(s: &State, l: &Layout) -> f32 {
    if !s.search_query.is_empty() {
        let n = s.search_results().len();
        return (n as f32 * l.row_h - l.list_view_h(View::AllSongs)).max(0.0);
    }
    match s.view {
        View::Settings => crate::ui::settings::max_scroll(s, l),
        View::Playlists => l.pl_max_scroll(s.cfg.playlists.len()),
        View::Artists | View::Albums => {
            let artists = s.view == View::Artists;
            let grid = if artists { s.artist_grid } else { s.album_grid };
            let n = if artists { s.artist_groups.len() } else { s.album_order.len() };
            let content = if grid {
                let cols = l.grid_cols(if artists { 130.0 } else { 150.0 });
                let wcell = (l.content_w() - 16.0 * (cols as f32 - 1.0)) / cols as f32;
                n.div_ceil(cols) as f32 * (wcell + 52.0)
            } else {
                n as f32 * crate::layout::CARD_ROW_H
            };
            (content - l.grid_view_h()).max(0.0)
        }
        View::Library => l.home_max_scroll(s.order.len()),
        View::Artist(_) | View::Album(_) => {
            let content = s.order.len() as f32 * ROW_H;
            (content - l.detail_list_h()).max(0.0)
        }
        View::Queue => {
            let n = s.queue_display().len();
            (n as f32 * crate::layout::QUEUE_ROW_H - l.list_view_h(View::Queue)).max(0.0)
        }
        _ => (s.rows_h - l.list_view_h(s.view)).max(0.0),
    }
}

/// 列表行命中（歌曲表 / 队列页 / 歌单页 / 网格）。
pub(crate) fn hit_rows(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    // 空态按钮
    if matches!(s.view, View::Library | View::AllSongs) && s.order.is_empty() {
        if rect_hit(&l.empty_add_btn(), x, y) { h.btn = ids::ADD_FOLDER; }
        return;
    }
    if s.view == View::Settings { return; }

    // 歌手/专辑网格
    if matches!(s.view, View::Artists | View::Albums) {
        let artists = s.view == View::Artists;
        let grid = if artists { s.artist_grid } else { s.album_grid };
        let n = if artists { s.artist_groups.len() } else { s.album_order.len() };
        let area_top = l.grid_area_top();
        let min_w = if artists { 130.0 } else { 150.0 };
        let cols = l.grid_cols(min_w);
        let w = l.content_w();
        let scroll = s.scroll_list;
        if y < area_top || y > l.main_y + l.main_h { return; }
        if grid {
            let wcell = (w - 16.0 * (cols as f32 - 1.0)) / cols as f32;
            for i in 0..n {
                let r = i / cols;
                let ry = area_top + r as f32 * (wcell + 52.0) - scroll;
                let cx = l.content_left() + (i % cols) as f32 * (wcell + 16.0);
                let rect_i = rect(cx, ry, wcell, wcell + 44.0);
                if rect_hit(&rect_i, x, y) { h.card_idx = Some(i); return; }
            }
        } else {
            let rh = crate::layout::CARD_ROW_H;
            let idx = ((y - area_top + scroll) / rh).floor();
            if idx >= 0.0 && (idx as usize) < n {
                h.card_idx = Some(idx as usize);
                return;
            }
        }
        return;
    }

    if s.view == View::Queue {
        if rect_hit(&l.queue_page_clear_btn(), x, y) { h.btn = ids::QUEUE_CLEAR_PAGE; return; }
        if rect_hit(&l.queue_save_btn(), x, y) { h.btn = ids::QUEUE_SAVE; return; }
        let top = l.list_top(View::Queue);
        let n = s.queue_display().len();
        let row_h = crate::layout::QUEUE_ROW_H;
        let max = (n as f32 * row_h - l.list_view_h(View::Queue)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max).round();
        if y >= top && y < l.main_y + l.main_h {
            let rel = y - top + scroll;
            if rel >= 0.0 && rel < n as f32 * row_h {
                let i = (rel / row_h) as usize;
                if x >= l.content_right() - 26.0 && x <= l.content_right() {
                    h.queue_remove = Some(i);
                } else {
                    h.row = Some(i);
                }
            }
        }
        return;
    }

    if s.view == View::Playlists {
        let n = s.cfg.playlists.len();
        let scroll = s.scroll_list.clamp(0.0, l.pl_max_scroll(n)).round();
        for i in 0..n {
            let mut r = l.pl_row(i);
            r.top -= scroll as i32;
            r.bottom -= scroll as i32;
            if rect_hit(&r, x, y) {
                let mut d = l.pl_delete_btn(i);
                d.top -= scroll as i32;
                d.bottom -= scroll as i32;
                if rect_hit(&d, x, y) { h.btn = ids::PL_DELETE; h.row = Some(i); }
                else { h.row = Some(i); }
                return;
            }
        }
        return;
    }

    // 首页：整页滚动，行起点走 home_list_top
    if s.view == View::Library {
        let scroll = s.scroll_list.clamp(0.0, l.home_max_scroll(s.rows.len())).round();
        let list_top = l.home_list_top();
        if y >= list_top && y < l.main_y + l.main_h
            && x >= l.main_x && x < l.main_x + l.main_w {
            let rel = y - list_top + scroll;
            if rel >= 0.0 && rel < s.rows_h {
                let i = s.row_at(rel);
                if s.rows.get(i).is_some() { h.row = Some(i); }
            }
        }
        return;
    }

    // 歌曲表类视图
    let table_top = match s.view {
        View::Artist(_) | View::Album(_) => l.detail_table_top(),
        _ => l.table_top(s.view),
    };
    let list_top = table_top + 34.0;
    let view_h = match s.view {
        View::Artist(_) | View::Album(_) => l.detail_list_h(),
        _ => (l.main_y + l.main_h - 12.0 - list_top).max(0.0),
    };
    let max = (s.rows_h - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max).round();
    if y >= list_top && y < l.main_y + l.main_h && x >= l.main_x && x < l.main_x + l.main_w {
        let rel = y - list_top + scroll;
        if rel >= 0.0 && rel < s.rows_h {
            let i = s.row_at(rel);
            if s.rows.get(i).is_some() {
                // 歌单详情：行尾移除键；其它表整行可选
                if matches!(s.view, View::Playlist(_)) && x >= l.content_right() - 34.0 {
                    h.heart = Some(i);
                } else {
                    h.row = Some(i);
                }
            }
        }
    }
}
