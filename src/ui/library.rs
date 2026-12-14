//! 曲库一族页面的统一绘制：首页 / 歌手 / 专辑 / 歌手详情 / 专辑详情 / 歌曲表。
//!
//! 所有列表与卡片共用 `list::track_row`、`widgets` 控件与 `layout` 几何，
//! 避免每页各画一套导致的坐标漂移。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{Layout, CARD_ROW_H, ROW_H};
use crate::render::gfx::{
    clip_end, draw_icon, fill_round, fill_round_grad, label, label_top, text,
    text_center_y, text_w,
};
use crate::state::State;
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_on_grad, c_on_grad_soft, c_text, ga, th,
};
use crate::ui::icons::Icon;
use crate::ui::list::{track_row, RowIcon, TrackRow};
use crate::ui::scroll;
use crate::ui::widgets;

/// 表头：`# 歌曲 歌手 专辑 时长`。
pub(crate) unsafe fn draw_table_header_g(_g: *mut c_void, hdc: HDC, top: f32,
                                           tx: f32, ax: f32, alx: f32, right: f32) {
    let cy = top + 17.0;
    let hash_w = crate::render::gfx::text_w(hdc, "#", F_10, W_MED) as f32;
    // 序号列中心与行序号共用同一个式子（tx 就是封面列起点）
    text_center_y(hdc, "#", tx - crate::layout::COL_GAP - crate::layout::COL_IDX * 0.5
                  - hash_w * 0.5, cy, c_mute(), F_10, W_MED);
    // 表头与行同 grid：`歌曲` 对齐到 2fr 列起点（行内封面也在该点），
    // 不跟到歌名起点，否则表头会比行内容右移 44px。
    label(hdc, "歌曲", tx, cy, ax - tx - crate::layout::COL_GAP, c_mute(), F_10, W_MED);
    label(hdc, "歌手", ax, cy, alx - ax - crate::layout::COL_GAP, c_mute(), F_10, W_MED);
    label(hdc, "专辑", alx, cy,
          right - crate::layout::COL_DUR - crate::layout::COL_GAP - alx,
          c_mute(), F_10, W_MED);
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

/// 居中截断文字（居中版 `label`，用于网格卡片的名字 / 副标题）。
#[allow(clippy::too_many_arguments)]
unsafe fn label_center(hdc: HDC, txt: &str, cx: f32, cy: f32, max_w: f32,
                       color: u32, size: i32, weight: i32) {
    if txt.is_empty() { return; }
    let s = crate::render::gfx::ellipsize(hdc, txt, size, weight, max_w.max(8.0) as i32);
    let tw = text_w(hdc, &s, size, weight) as f32;
    text_center_y(hdc, &s, cx - tw * 0.5, cy, color, size, weight);
}

/// 卡片 hover 播放角标：accent 实心圆 + 白色 play（设计稿 `.play-badge`）。
unsafe fn draw_play_badge(g: *mut c_void, hdc: HDC, r: winapi::shared::windef::RECT, icon: f32) {
    let (x, y) = (r.left as f32, r.top as f32);
    let w = (r.right - r.left) as f32;
    fill_round(g, x, y, w, w, w * 0.5, crate::theme::g_accent());
    draw_icon(g, hdc, Icon::Play, x + w * 0.5 + 0.5, y + w * 0.5, icon,
              crate::theme::g_on_accent());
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

    // 问候：计数跟实测标题宽 + 10，不写死偏移
    widgets::title_with_meta(hdc, x, l.home_hello_y() - scroll, "晚上好",
                             &format!("为你准备了 {} 首歌", s.alive_count()), w);

    // ---- Hero 卡 -----------------------------------------------------------
    let hg = l.hero_inner(scroll);
    let hy = hg.y;
    let (c1, c2) = (th().accent, th().accent2);
    fill_round_grad(g, hg.x, hy, hg.w, hg.h, R_XL, ga(255, c1), ga(255, c2));

    let (cur_title, cur_artist, cur_album) = s.current.and_then(|i| s.tracks.get(i))
        .map(|t| (t.title.clone(),
                  if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() },
                  t.album.clone()))
        .unwrap_or_else(|| ("从列表中选择一首开始".to_string(), String::new(), String::new()));

    // 「继续收听」胶囊：设计稿 `padding 5px 10px`、图标 12、gap 6、字号 10/600
    {
        let tw = text_w(hdc, "继续收听", F_10, W_SEMI) as f32;
        let tag_w = 10.0 + 12.0 + 6.0 + tw + 10.0;
        let tag_x = hg.x + hg.pad;
        let tag_y = hy + 26.0;
        fill_round(g, tag_x, tag_y, tag_w, 24.0, 12.0, ga(46, (255, 255, 255)));
        draw_icon(g, hdc, Icon::Play, tag_x + 10.0 + 6.0, tag_y + 12.0, 12.0,
                  ga(255, (255, 255, 255)));
        text_center_y(hdc, "继续收听", tag_x + 10.0 + 12.0 + 6.0, tag_y + 12.0,
                      c_on_grad(), F_10, W_SEMI);
    }

    label_top(hdc, &cur_title, hg.x + hg.pad, hy + 56.0, hg.text_w,
              c_on_grad(), F_HERO, W_BOLD);
    let sub = if cur_album.is_empty() { cur_artist.clone() }
              else if cur_artist.is_empty() { cur_album.clone() }
              else { format!("{cur_artist} · {cur_album}") };
    label(hdc, &sub, hg.x + hg.pad, hy + 106.0, hg.text_w,
          c_on_grad_soft(0.82), F_SM, W_REG);

    // 按钮：白色主按钮 + 半透明次按钮（宽度按文字实测，几何来自 layout）
    let (play_txt, play_icon) = if s.playing { ("暂停", Icon::Pause) } else { ("播放", Icon::Play) };
    let play_r = l.hero_btn(0, scroll, s.playing);
    widgets::button(g, hdc, play_r, widgets::ButtonKind::Light, play_txt, Some(play_icon),
                    s.hover_btn == crate::ui::ids::HERO_PLAY,
                    s.pressed_btn == crate::ui::ids::HERO_PLAY);
    let album_r = l.hero_btn(1, scroll, s.playing);
    widgets::button(g, hdc, album_r, widgets::ButtonKind::Ghost, "查看专辑", Some(Icon::Disc),
                    s.hover_btn == crate::ui::ids::HERO_ALBUM,
                    s.pressed_btn == crate::ui::ids::HERO_ALBUM);

    // 封面（右侧，设计稿 `transform:rotate(4deg)`）
    let (cx, cy, cs) = (hg.cover_x, hg.cover_y, hg.cover);
    let cover_img = current_cover(s).map(|c| (c.img, c.px));
    crate::render::gfx::draw_cover_rotated(
        g, cover_img.map(|(i, _)| i), cover_img.map(|(_, p)| p).unwrap_or(0),
        cx, cy, cs, R_LG, 4.0,
        crate::theme::cover_grad(s.current.unwrap_or(0)),
    );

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

    widgets::title_with_meta(hdc, x, l.grid_title_y(), title,
                             &format!("{} {}", count, if artists { "位" } else { "张" }), w);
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
        let wcell = l.grid_cell_w(cols);
        let cell_h = l.grid_cell_h(cols, artists);
        let first_row = (scroll / (cell_h + 20.0)).floor().max(0.0) as usize;
        for i in (first_row * cols)..count {
            let cell = l.grid_cell(i, cols, scroll, artists);
            let (cx, y) = (cell.left as f32, cell.top as f32);
            if y > area_top + view_h { break; }
            if y + cell_h < area_top { continue; }
            if s.hover_card == Some(i) {
                widgets::row_bg(g, cx, y, wcell, cell_h, true, false, false);
            }
            if artists {
                let name = s.artist_groups.get(i).map(|g| g.0.clone()).unwrap_or_default();
                let samples = s.artist_groups.get(i).map(|g| g.1.len()).unwrap_or(0);
                // 圆形头像：cell 内缩 10（设计稿 `padding:14px 10px`）
                let ava = wcell - 20.0;
                let (avx, avy) = (cx + 10.0, y + 14.0);
                fill_round(g, avx, avy, ava, ava, ava * 0.5, ga(46, th().accent));
                let letter = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
                let tw = text_w(hdc, &letter, 34, 700) as f32;
                text_center_y(hdc, &letter, avx + (ava - tw) * 0.5, avy + ava * 0.5,
                              c_on_grad(), 34, 700);
                // 名字 13/600（居中，设计稿 `text-align:center`）
                label_center(hdc, &name, cx + wcell * 0.5, avy + ava + 12.0 + 9.0,
                             wcell - 8.0, c_text(), F_MD, W_SEMI);
                label_center(hdc, &format!("{samples} 首"), cx + wcell * 0.5,
                             avy + ava + 12.0 + 18.0 + 4.0 + 7.0,
                             wcell - 8.0, c_mute(), F_XS, W_REG);
                // hover 播放角标
                if s.hover_card == Some(i) {
                    draw_play_badge(g, hdc, l.grid_badge(cell, true), 16.0);
                }
            } else {
                let key = s.album_order.get(i).copied().unwrap_or(0);
                let art = wcell - 16.0;
                let (ax, ay) = (cx + 8.0, y + 8.0);
                if let Some(c) = s.album_key_of_idx(key).and_then(|k| s.cache.covers.get(&k)) {
                    c.paint(g, ax, ay, art, R_LG);
                } else {
                    let (g1, g2) = crate::theme::cover_grad(i);
                    fill_round_grad(g, ax, ay, art, art, R_LG, g1, g2);
                }
                if let Some(a) = s.albums.get(key) {
                    // 名字 12/600 `margin-top:10px`，歌手 11/400 `margin-top:3px`
                    label(hdc, &a.name, ax, ay + art + 10.0 + 8.0, art,
                          c_text(), F_SM, W_SEMI);
                    label(hdc, &a.artist, ax, ay + art + 10.0 + 17.0 + 3.0 + 7.0, art,
                          c_mute(), F_XS, W_REG);
                }
                if s.hover_card == Some(i) {
                    draw_play_badge(g, hdc, l.grid_badge(cell, false), 17.0);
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
            // 设计稿 `.list-item{padding:0 12px;gap:14px}`，缩略图 44 r7（歌手圆头像用 50%）
            let (tx, th_thumb) = (x + 12.0, 44.0);
            let meta_x = tx + th_thumb + 14.0;
            let meta_w = (x + w - meta_x - 44.0).max(80.0);
            if artists {
                fill_round(g, tx, cy - th_thumb * 0.5, th_thumb, th_thumb, 22.0, ga(46, th().accent));
                let letter = name.chars().next().map(|c| c.to_string()).unwrap_or_default();
                let tw = text_w(hdc, &letter, 18, 700) as f32;
                text_center_y(hdc, &letter, tx + th_thumb * 0.5 - tw * 0.5, cy, c_text(), 18, 700);
            } else {
                let key = s.album_order.get(i).copied().unwrap_or(0);
                if let Some(c) = s.album_key_of_idx(key).and_then(|k| s.cache.covers.get(&k)) {
                    c.paint(g, tx, cy - th_thumb * 0.5, th_thumb, 7.0);
                } else {
                    let (g1, g2) = crate::theme::cover_grad(i);
                    fill_round_grad(g, tx, cy - th_thumb * 0.5, th_thumb, th_thumb, 7.0, g1, g2);
                }
            }
            // 名字 13/600 + 副标题 11/400 `margin-top:3px`
            label(hdc, &name, meta_x, cy - 8.0, meta_w, c_text(), F_MD, W_SEMI);
            label(hdc, &sub, meta_x, cy + 11.0, meta_w, c_mute(), F_XS, W_REG);
            draw_icon(g, hdc, Icon::ChevronRight, x + w - 20.0, cy, 14.0,
                      crate::theme::g_mute());
        }
    }
    clip_end(g, hdc, clip);

    let content_h = l.grid_content_h(count, artists, grid);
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
    // 底部压暗：设计稿 `linear-gradient(0deg,rgba(0,0,0,.55),rgba(0,0,0,.05))`。
    // 整块铺在 Banner 上做竖向渐变，不能只盖下半段——那会留一条硬横线。
    crate::render::gfx::fill_round_grad_v(g, x, hy, w, hh, R_2XL,
                                          ga(13, (0, 0, 0)), ga(140, (0, 0, 0)));

    // 封面
    let (cvx, cvy, cs) = l.detail_cover();
    if let Some(c) = cover {
        c.paint(g, cvx, cvy, cs, if round { cs * 0.5 } else { R_LG });
    } else if round {
        fill_round(g, cvx, cvy, cs, cs, cs * 0.5, ga(72, (255, 255, 255)));
        let letter = title.chars().next().map(|c| c.to_string()).unwrap_or_default();
        let tw = text_w(hdc, &letter, 48, 700) as f32;
        text_center_y(hdc, &letter, cvx + cs * 0.5 - tw * 0.5, cvy + cs * 0.5,
                      c_on_grad(), 48, 700);
    } else {
        let (g1, g2) = crate::theme::cover_grad(0);
        fill_round_grad(g, cvx, cvy, cs, cs, R_LG, g1, g2);
    }

    let tx = l.detail_info_x();
    // 文字锚点由 layout 统一给出（贴着 Banner 底部堆叠，见 `detail_text_anchors`）
    let (kind_cy, title_top, stat_cy) = l.detail_text_anchors();
    let tw = (hero.right as f32 - tx - 26.0).max(120.0);
    label(hdc, kind, tx, kind_cy, 200.0, c_on_grad_soft(0.85), F_10, W_BOLD);
    label_top(hdc, title, tx, title_top, tw, c_on_grad(), F_DETAIL - 10, W_BOLD);
    label(hdc, stat, tx, stat_cy, tw, c_on_grad_soft(0.85), F_SM, W_REG);
    widgets::button(g, hdc, l.detail_btn(0), widgets::ButtonKind::Light, "播放全部",
                    Some(Icon::Play), s.hover_btn == crate::ui::ids::PLAY_ALL,
                    s.pressed_btn == crate::ui::ids::PLAY_ALL);
    // 设计稿第二个动作：「加入歌单」（图上幽灵按钮）
    widgets::button(g, hdc, l.detail_btn(1), widgets::ButtonKind::Ghost, "加入歌单",
                    Some(Icon::Plus), s.hover_btn == crate::ui::ids::DETAIL_ADD_PL,
                    s.pressed_btn == crate::ui::ids::DETAIL_ADD_PL);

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
