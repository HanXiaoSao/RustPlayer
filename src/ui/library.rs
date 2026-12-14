//! 曲库一族页面的统一绘制：首页 / 歌手 / 专辑 / 歌手详情 / 专辑详情 / 歌曲表。
//!
//! 所有列表与卡片共用 `list::track_row`、`widgets` 控件与 `layout` 几何，
//! 避免每页各画一套导致的坐标漂移。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect, Layout, CARD_ROW_H, ROW_H};
use crate::render::gfx::{
    clip_end, draw_icon, fill_round, fill_round_grad, label, label_top, text,
    text_center_y, text_w,
};
use crate::state::State;
use crate::theme::scale::*;
use crate::theme::{c_mute, c_text, g_hover_bg, ga, th};
use crate::ui::icons::Icon;
use crate::ui::list::{track_row, RowIcon, TrackRow};
use crate::ui::scroll;
use crate::ui::widgets;

/// 表头：`# 歌曲 歌手 专辑 时长`。
pub(crate) unsafe fn draw_table_header_g(_g: *mut c_void, hdc: HDC, top: f32,
                                           tx: f32, ax: f32, alx: f32, right: f32) {
    let cy = top + 17.0;
    let hash_w = crate::render::gfx::text_w(hdc, "#", F_10, W_MED) as f32;
    text_center_y(hdc, "#", tx - 44.0 + 18.0 - hash_w * 0.5, cy, c_mute(), F_10, W_MED);
    label(hdc, "歌曲", tx, cy, ax - tx - 12.0, c_mute(), F_10, W_MED);
    label(hdc, "歌手", ax, cy, alx - ax - 12.0, c_mute(), F_10, W_MED);
    label(hdc, "专辑", alx, cy, right - alx - 12.0, c_mute(), F_10, W_MED);
    crate::render::gfx::text_right_center_y(hdc, "时长", right, cy, c_mute(), F_10, W_MED);
}

/// 歌曲行批量绘制（唯一实现）：`top` 是第一行在屏幕上的 y（已扣滚动）。
/// 只画与 `[clip_top, clip_top + clip_h]` 相交的行，裁剪由本函数成对完成。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_song_rows(
    g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
    top: f32, rows: &[usize], row_h: f32, can_remove: bool,
    clip_top: f32, clip_h: f32,
) {
    if rows.is_empty() || clip_h <= 0.0 { return; }
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.content_left();
    let first = ((clip_top - top) / row_h).floor().max(0.0) as usize;
    let last = ((((clip_top + clip_h - top) / row_h).ceil().max(0.0) as usize) + 1)
        .min(rows.len());
    if first >= last { return; }
    let clip = scroll::main_clip(g, hdc, l, clip_top, clip_h);
    for (i, &ti) in rows.iter().enumerate().take(last).skip(first) {
        let Some(track) = s.tracks.get(ti) else { continue };
        let y = top + i as f32 * row_h;
        if y + row_h < clip_top - 2.0 || y > clip_top + clip_h + 2.0 { continue; }
        track_row(g, hdc, &TrackRow {
            track,
            y,
            h: row_h,
            cols: (tx, ax, alx, right),
            x0,
            w: l.content_w(),
            cur: Some(ti) == s.current,
            hover: s.hover_row == Some(i),
            picked: s.selected == Some(ti) || s.sel.contains(&ti),
            held: s.pressed_row == Some(i),
            icon: if can_remove { RowIcon::Remove } else { RowIcon::None },
            index: i as u32 + 1,
        });
    }
    clip_end(g, hdc, clip);
}

/// 歌曲表（全部歌曲 / 歌手详情 / 专辑详情 / 歌单详情共用）。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_song_table(
    g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
    table_top: f32, view_h: f32, row_h: f32, list: &[usize],
    can_remove: bool, empty_text: &str,
) {
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.content_left();
    let list_top = table_top + 34.0;
    let content = list.len() as f32 * row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll).round();

    draw_table_header_g(g, hdc, table_top, tx, ax, alx, right);

    if list.is_empty() {
        text(hdc, empty_text, x0 as i32, (list_top + 24.0) as i32, c_mute(), F_MD, W_REG);
        return;
    }

    draw_song_rows(g, hdc, s, l, list_top - scroll, list, row_h, can_remove,
                   list_top, view_h);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content,
                s.scroll_fade, s.scroll_hover);
}

/// 当前曲目的封面（缓存里 160px 那张）。
fn current_cover(s: &State) -> Option<&crate::render::cover::Cover> {
    s.current
        .and_then(|ti| s.tracks.get(ti))
        .and_then(|t| s.album_key_of_idx(t.album_idx))
        .and_then(|key| s.cache.covers.get(&key))
}

/// 首页：问候语 + Hero（继续收听）+ 全部歌曲。
pub(crate) unsafe fn draw_home(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if s.order.is_empty() && s.folder_filter.is_none() {
        crate::ui::content::draw_empty_state(g, hdc, s, l, "还没有音乐",
            "添加音乐文件夹，开始构建你的曲库。", true);
        return;
    }

    let x = l.content_left();
    let w = l.content_w();
    let top = l.view_top();
    let view_h = l.main_h;

    // 整页统一滚动：问候 / Hero / 标题 / 表头 / 行都减同一个 scroll
    let max = l.home_max_scroll(s.order.len());
    let scroll = s.scroll_list.clamp(0.0, max).round();
    let clip = scroll::main_clip(g, hdc, l, top, view_h);

    // 问候
    label(hdc, "晚上好", x, l.home_hello_y() - scroll, 160.0, c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("为你准备了 {} 首歌", s.alive_count()),
          x + 92.0, l.home_hello_y() + 2.0 - scroll, 320.0, c_mute(), F_LG, W_REG);

    // ---- Hero 卡 -----------------------------------------------------------
    let hero = l.hero_rect();
    let hy = hero.top as f32 - scroll;
    let hw = (hero.right - hero.left) as f32;
    let hh = (hero.bottom - hero.top) as f32;
    let (c1, c2) = (th().accent, th().accent2);
    fill_round_grad(g, x, hy, hw, hh, R_XL, ga(255, c1), ga(255, c2));

    let (cur_title, cur_artist, cur_album) = s.current.and_then(|i| s.tracks.get(i))
        .map(|t| (t.title.clone(),
                  if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() },
                  t.album.clone()))
        .unwrap_or_else(|| ("从列表中选择一首开始".to_string(), String::new(), String::new()));

    // 「继续收听」胶囊
    fill_round(g, x + 30.0, hy + 26.0, 94.0, 24.0, 12.0, ga(46, (255, 255, 255)));
    draw_icon(g, hdc, Icon::Play, x + 44.0, hy + 38.0, 11.0, ga(255, (255, 255, 255)));
    text_center_y(hdc, "继续收听", x + 56.0, hy + 38.0, ga(255, (255, 255, 255)), F_10, W_SEMI);

    label_top(hdc, &cur_title, x + 30.0, hy + 56.0, (hw - 240.0).max(120.0),
              ga(255, (255, 255, 255)), F_HERO, W_BOLD);
    let sub = if cur_album.is_empty() { cur_artist.clone() }
              else if cur_artist.is_empty() { cur_album.clone() }
              else { format!("{cur_artist} · {cur_album}") };
    label(hdc, &sub, x + 30.0, hy + 106.0, (hw - 240.0).max(120.0),
          ga(210, (255, 255, 255)), F_SM, W_REG);

    // 按钮：白色主按钮 + 半透明次按钮
    let play_r = rect(x + 30.0, hy + 126.0, 104.0, 34.0);
    let (play_txt, play_icon) = if s.playing { ("暂停", Icon::Pause) } else { ("播放", Icon::Play) };
    widgets::button(g, hdc, play_r, widgets::ButtonKind::Light, play_txt, Some(play_icon),
                    s.hover_btn == crate::ui::ids::HERO_PLAY,
                    s.pressed_btn == crate::ui::ids::HERO_PLAY);
    let album_r = rect(x + 144.0, hy + 126.0, 104.0, 34.0);
    widgets::button(g, hdc, album_r, widgets::ButtonKind::Ghost, "查看专辑", Some(Icon::Disc),
                    s.hover_btn == crate::ui::ids::HERO_ALBUM,
                    s.pressed_btn == crate::ui::ids::HERO_ALBUM);

    // 封面（右侧）
    let cs = 132.0;
    let cx = x + hw - cs - 30.0;
    let cy = hy + (hh - cs) * 0.5;
    if let Some(c) = current_cover(s) {
        c.paint(g, cx, cy, cs, R_LG);
    } else {
        let (g1, g2) = crate::theme::cover_grad(s.current.unwrap_or(0));
        fill_round_grad(g, cx, cy, cs, cs, R_LG, g1, g2);
    }

    // ---- 全部歌曲 ---------------------------------------------------------
    let section_cy = l.home_section_cy() - scroll;
    widgets::section_head(hdc, x, section_cy, "全部歌曲",
                          &format!("{} 首", s.alive_count()), w);
    let table_top = l.home_table_top() - scroll;
    draw_table_header_g(g, hdc, table_top, l.cols().0, l.cols().1, l.cols().2, l.cols().3);
    draw_song_rows(g, hdc, s, l, l.home_list_top() - scroll, &s.order, ROW_H, false,
                   top, view_h);
    // 底部留白之后不再绘制内容
    if s.order.is_empty() {
        text(hdc, "当前文件夹下没有歌曲", x as i32, (l.home_list_top() - scroll + 24.0) as i32,
             c_mute(), F_MD, W_REG);
    }

    clip_end(g, hdc, clip);
    scroll::bar(g, l, top, view_h, scroll, max,
                (l.home_list_top() - l.view_top()) + s.order.len() as f32 * ROW_H + 40.0,
                s.scroll_fade, s.scroll_hover);
}

/// 歌手网格 / 列表
pub(crate) unsafe fn draw_artists(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    draw_grid_page(g, hdc, s, l, true);
}

/// 专辑网格 / 列表
pub(crate) unsafe fn draw_albums(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    draw_grid_page(g, hdc, s, l, false);
}

/// 网格页统一实现：歌手（圆形头像）和专辑（封面方块）共用。
unsafe fn draw_grid_page(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, artists: bool) {
    let x = l.content_left();
    let w = l.content_w();
    let title = if artists { "歌手" } else { "专辑" };
    let count = if artists { s.artist_groups.len() } else { s.album_order.len() };
    let grid = if artists { s.artist_grid } else { s.album_grid };

    label(hdc, title, x, l.grid_title_y(), 200.0, c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("{} {}", count, if artists { "位" } else { "张" }), x + 78.0,
          l.grid_title_y() + 2.0, 200.0, c_mute(), F_LG, W_REG);
    let lead = if artists { "浏览你的音乐库，按歌手发现熟悉的声音。" }
               else { "按专辑整理你的收藏，点封面即可播放。" };
    label(hdc, lead, x, l.grid_lead_y(), w, c_mute(), F_SM, W_REG);

    widgets::section_head(hdc, x, l.grid_sub_y(),
                          if artists { "全部歌手" } else { "全部专辑" }, "", w);
    let (gi, li, ids_pair) = if artists {
        (Icon::Grid, Icon::List, (crate::ui::ids::ARTIST_GRID, crate::ui::ids::ARTIST_LIST))
    } else {
        (Icon::Grid, Icon::List, (crate::ui::ids::ALBUM_GRID, crate::ui::ids::ALBUM_LIST))
    };
    for (i, (txt, ic)) in [("网格", gi), ("列表", li)].iter().enumerate() {
        let r = l.grid_tool_btn(i);
        let on = (i == 0) == grid;
        widgets::tool_button(g, hdc, r, txt, Some(*ic), on,
                             s.hover_btn == if i == 0 { ids_pair.0 } else { ids_pair.1 });
    }

    let area_top = l.grid_area_top();
    let view_h = l.grid_view_h();
    let min_w = if artists { 130.0 } else { 150.0 };
    let cols = l.grid_cols(min_w);
    let scroll = s.scroll_list;
    let clip = scroll::main_clip(g, hdc, l, area_top, view_h);

    if count == 0 {
        let hint = if artists { "还没有歌手信息，扫描媒体库后会自动分组。" }
                   else { "还没有专辑，扫描媒体库后会自动聚合。" };
        text(hdc, hint, x as i32, (area_top + 30.0) as i32, c_mute(), F_MD, W_REG);
    } else if grid {
        let wcell = (w - 16.0 * (cols as f32 - 1.0)) / cols as f32;
        let cell_h = wcell + 52.0;
        let first_row = (scroll / cell_h).floor().max(0.0) as usize;
        for i in (first_row * cols)..count {
            let r = i / cols;
            let y = area_top + r as f32 * cell_h - scroll;
            if y > area_top + view_h { break; }
            if y + cell_h < area_top { continue; }
            let cx = x + (i % cols) as f32 * (wcell + 16.0);
            if s.hover_card == Some(i) {
                fill_round(g, cx - 6.0, y - 6.0, wcell + 12.0, wcell + 52.0, R_XL, g_hover_bg());
            }
            if artists {
                let name = s.artist_groups.get(i).map(|g| g.0.clone()).unwrap_or_default();
                let samples = s.artist_groups.get(i).map(|g| g.1.len()).unwrap_or(0);
                fill_round(g, cx, y, wcell, wcell, wcell * 0.5, ga(46, th().accent));
                let letter = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
                let tw = text_w(hdc, &letter, 34, 700) as f32;
                text_center_y(hdc, &letter, cx + (wcell - tw) * 0.5, y + wcell * 0.5,
                              ga(235, (255, 255, 255)), 34, 700);
                label(hdc, &name, cx, y + wcell + 16.0, wcell, c_text(), F_MD, W_SEMI);
                text_center_y(hdc, &format!("{samples} 首"), cx + wcell * 0.5 - 18.0,
                              y + wcell + 34.0, c_mute(), F_XS, W_REG);
            } else {
                let key = s.album_order.get(i).copied().unwrap_or(0);
                if let Some(c) = s.album_key_of_idx(key).and_then(|k| s.cache.covers.get(&k)) {
                    c.paint(g, cx, y, wcell, R_LG);
                } else {
                    let (g1, g2) = crate::theme::cover_grad(i);
                    fill_round_grad(g, cx, y, wcell, wcell, R_LG, g1, g2);
                }
                if let Some(a) = s.albums.get(key) {
                    label(hdc, &a.name, cx, y + wcell + 14.0, wcell, c_text(), F_SM, W_SEMI);
                    label(hdc, &a.artist, cx, y + wcell + 31.0, wcell, c_mute(), F_XS, W_REG);
                }
            }
        }
    } else {
        let rh = CARD_ROW_H;
        let first = (scroll / rh).floor() as usize;
        for i in first..count {
            let y = area_top + i as f32 * rh - scroll;
            if y > area_top + view_h { break; }
            if y + rh < area_top { continue; }
            let hot = s.hover_card == Some(i);
            widgets::row_bg(g, x, y, w, rh, hot, false, false);
            let cy = y + rh * 0.5;
            let (name, sub) = if artists {
                let name = s.artist_groups.get(i).map(|g| g.0.clone()).unwrap_or_default();
                let n = s.artist_groups.get(i).map(|g| g.1.len()).unwrap_or(0);
                (name, format!("{n} 首"))
            } else {
                let key = s.album_order.get(i).copied().unwrap_or(0);
                let (name, artist) = s.albums.get(key)
                    .map(|a| (a.name.clone(), a.artist.clone()))
                    .unwrap_or_default();
                (name, artist)
            };
            if artists {
                fill_round(g, x + 4.0, y + 9.0, 44.0, 44.0, 22.0, ga(46, th().accent));
                let letter = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
                let tw = text_w(hdc, &letter, 18, 700) as f32;
                text_center_y(hdc, &letter, x + 26.0 - tw * 0.5, cy, c_text(), 18, 700);
                label(hdc, &name, x + 62.0, cy - 8.0, (w - 150.0).max(80.0), c_text(), F_MD, W_SEMI);
                label(hdc, &sub, x + 62.0, cy + 11.0, (w - 150.0).max(80.0), c_mute(), F_XS, W_REG);
            } else {
                let key = s.album_order.get(i).copied().unwrap_or(0);
                if let Some(c) = s.album_key_of_idx(key).and_then(|k| s.cache.covers.get(&k)) {
                    c.paint(g, x + 4.0, y + 9.0, 44.0, R_SM);
                } else {
                    let (g1, g2) = crate::theme::cover_grad(i);
                    fill_round_grad(g, x + 4.0, y + 9.0, 44.0, 44.0, R_SM, g1, g2);
                }
                label(hdc, &name, x + 62.0, cy - 8.0, (w - 150.0).max(80.0), c_text(), F_MD, W_SEMI);
                label(hdc, &sub, x + 62.0, cy + 11.0, (w - 150.0).max(80.0), c_mute(), F_XS, W_REG);
            }
            draw_icon(g, hdc, Icon::ChevronRight, x + w - 14.0, cy, 14.0, crate::theme::g_mute());
        }
    }
    clip_end(g, hdc, clip);

    let content_h = if grid {
        let wcell = (w - 16.0 * (cols as f32 - 1.0)) / cols as f32;
        count.div_ceil(cols) as f32 * (wcell + 52.0)
    } else {
        count as f32 * CARD_ROW_H
    };
    let max_scroll = (content_h - view_h).max(0.0);
    scroll::bar(g, l, area_top, view_h, scroll, max_scroll, content_h,
                s.scroll_fade, s.scroll_hover);
}

/// 歌手详情页
pub(crate) unsafe fn draw_artist_detail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, ai: usize) {
    let Some((name, _)) = s.artist_groups.get(ai).cloned() else { return };
    let stat = format!("{} 首 · 本地音乐", s.order.len());
    draw_detail_page(g, hdc, s, l, &name, "歌手", &stat, true, None, None);
}

/// 专辑详情页
pub(crate) unsafe fn draw_album_detail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, ai: usize) {
    let Some(a) = s.albums.get(ai).cloned() else { return };
    let stat = format!("{} · {} 首", a.artist, s.order.len());
    let cover = s.cache.covers.get(&a.key);
    draw_detail_page(g, hdc, s, l, &a.name, "专辑", &stat, false, cover, Some(a.key));
}

/// 详情页共用：渐变 Banner + 标题 + 曲目表。
#[allow(clippy::too_many_arguments)]
unsafe fn draw_detail_page(
    g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
    title: &str, kind: &str, stat: &str, round: bool,
    cover: Option<&crate::render::cover::Cover>, _key: Option<u64>,
) {
    let x = l.content_left();
    let w = l.content_w();
    let hero = l.detail_hero();
    let hy = hero.top as f32;
    let hh = (hero.bottom - hero.top) as f32;

    // Banner：用强调色渐变，不再写死紫色
    let (c1, c2) = (th().accent, th().accent2);
    fill_round_grad(g, x, hy, w, hh, R_2XL, ga(255, c1), ga(255, c2));
    // 底部压暗，保证白字可读（与设计稿的 ::after 遮罩等价）
    fill_round(g, x, hy + hh * 0.55, w, hh * 0.45, R_2XL, ga(60, (0, 0, 0)));

    // 封面
    let (cvx, cvy, cs) = l.detail_cover();
    if let Some(c) = cover {
        c.paint(g, cvx, cvy, cs, if round { cs * 0.5 } else { R_LG });
    } else if round {
        fill_round(g, cvx, cvy, cs, cs, cs * 0.5, ga(72, (255, 255, 255)));
        let letter = title.chars().next().map(|c| c.to_string()).unwrap_or_default();
        let tw = text_w(hdc, &letter, 48, 700) as f32;
        text_center_y(hdc, &letter, cvx + cs * 0.5 - tw * 0.5, cvy + cs * 0.5,
                      ga(245, (255, 255, 255)), 48, 700);
    } else {
        let (g1, g2) = crate::theme::cover_grad(0);
        fill_round_grad(g, cvx, cvy, cs, cs, R_LG, g1, g2);
    }

    let tx = l.detail_info_x();
    label(hdc, kind, tx, hy + 46.0, 200.0, ga(220, (255, 255, 255)), F_10, W_BOLD);
    label_top(hdc, title, tx, hy + 62.0, (hero.right as f32 - tx - 20.0).max(120.0),
              ga(255, (255, 255, 255)), F_DETAIL - 10, W_BOLD);
    label(hdc, stat, tx, hy + 122.0, (hero.right as f32 - tx - 20.0).max(120.0),
          ga(220, (255, 255, 255)), F_SM, W_REG);
    widgets::button(g, hdc, l.detail_play_btn(), widgets::ButtonKind::Light, "播放全部",
                    Some(Icon::Play), s.hover_btn == crate::ui::ids::PLAY_ALL,
                    s.pressed_btn == crate::ui::ids::PLAY_ALL);

    // 曲目表
    widgets::section_head(hdc, x, l.detail_section_cy(), "热门歌曲", "", w);
    let table_top = l.detail_table_top();
    let list_top = l.detail_list_top();
    let view_h = l.detail_list_h();
    let (txc, ax, alx, right) = l.cols();
    draw_table_header_g(g, hdc, table_top, txc, ax, alx, right);
    let content = s.order.len() as f32 * ROW_H;
    let max_scroll = (content - view_h).max(0.0);
    let sc = s.scroll_list.clamp(0.0, max_scroll).round();
    draw_song_rows(g, hdc, s, l, list_top - sc, &s.order, ROW_H, false,
                   list_top, view_h);
    scroll::bar(g, l, list_top, view_h, sc, max_scroll, content,
                s.scroll_fade, s.scroll_hover);
}
