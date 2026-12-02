//! 曲库一族：歌曲表 / 宫格 / 专辑列表 / 队列页 与列表区派发。
//!
//! 从 `content.rs` 迁出，纯平移：函数体与行为完全不变，只是文件不再无限增长。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{Layout, HEADER_H};
use crate::state::{norm_artist, GridKind, Row, State, View};
use crate::ui::cards;
use crate::ui::list::{row_backdrop, track_row, RowIcon, TrackRow};
use crate::ui::playlists::{pl_head, pl_pill};
use crate::ui::scroll;

use crate::render::gfx::{
    clip_end, ellipsize, fill_grad_region, fill_rect_gdi, fill_round, glyph_chevron, glyph_heart,
    glyph_play, text, text_center_y, text_right, text_right_center_y, text_w,
    COVER_RADIUS,
};
use crate::theme::{
    c_accent, c_dim, c_faint, c_mute, c_page, c_text, c_text2, control_fill, g_accent, g_dim,
    blend, g_text, ga, hov, rgb, th,
};

use crate::ui::content::{
    draw_az_rail, draw_empty_library, draw_empty_state, draw_library_header,
};

pub(crate) unsafe fn draw_grid(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let kind = s.grid_kind();
    let (title, sub) = match kind {
        GridKind::Albums => ("专辑".to_string(), format!("{} 张专辑", s.album_order.len())),
        GridKind::Tracks => {
            let t = match s.view {
                View::AllSongs => "全部歌曲".to_string(),
                View::Artists => "歌手".to_string(),
                View::Queue => "播放队列".to_string(),
                View::Recent => "最近播放".to_string(),
                View::Liked => "我喜欢".to_string(),
                _ => s.library_title(),
            };
            (t, format!("{} 首歌", s.order.len()))
        }
    };
    draw_library_header(g, hdc, s, l, &title, &sub);
    if s.grid_len() == 0 {
        match s.view {
            View::Liked => draw_empty_state(g, hdc, s, l, "还没有收藏",
                "点任意一首歌右边的红心，就会收进这里", false),
            View::Albums => draw_empty_state(g, hdc, s, l, "还没有专辑",
                "曲库里还没有带专辑标签的 FLAC", false),
            View::Recent => draw_empty_state(g, hdc, s, l, "还没有播放记录",
                "播放任意一首歌，这里就会出现最近听过的曲目", false),
            View::Queue | View::Settings => return,
            _ => draw_empty_library(g, hdc, s, l),
        }
        return;
    }

    let top = l.grid_y();
    let view_h = l.grid_view_h();
    let scroll = s.scroll_grid.clamp(0.0, s.grid_max_scroll(l)).round();
    let cw = l.card_w;

    // 封面走 GDI+ 的矩形裁剪，标题走 DC 裁剪：少一个，滚动时字就会爬到表头上
    let clip = scroll::main_clip(g, hdc, l, top, view_h);

    // 歌手排序时先画分组标题（与列表同一套歌手名），再画卡片
    for (gi, (name, _start, len)) in s.grid_groups.iter().enumerate() {
        let hy = top + s.grid_head_y[gi] - scroll;
        if hy > top + view_h || hy + HEADER_H < top { continue; }
        let cy = hy + HEADER_H * 0.5;
        let name_s = ellipsize(hdc, name, 13, 700, 260);
        text_center_y(hdc, &name_s, (l.main_x + 4.0) as f32, cy, c_text(), 13, 700);
        let nw = text_w(hdc, &name_s, 13, 700) as f32;
        text_center_y(hdc, &format!("{} 首", len), (l.main_x + 16.0 + nw) as f32, cy,
                      c_faint(), 10, 400);
        fill_round(g, l.main_x + 4.0, hy + HEADER_H - 1.0, l.main_w - 12.0, 1.0, 0.5, hov(12));
    }

    for slot in 0..s.grid_len() {
        let x = s.grid_card_x(slot);
        let y = top + s.grid_card_y(slot) - scroll;
        if y > top + view_h + 12.0 || y + l.card_h < top - 12.0 { continue; }

        let hover = s.hover_card == Some(slot);
        let (label, sub_label, playing, cover_ai) = match kind {
            GridKind::Albums => {
                let ai = s.album_order[slot];
                let a = &s.albums[ai];
                (a.name.clone(), a.artist.clone(),
                 s.album_of_current() == Some(ai), Some(ai))
            }
            GridKind::Tracks => {
                let ti = s.order[slot];
                let t = &s.tracks[ti];
                let artist = if t.artist.is_empty() {
                    "未知艺术家".to_string()
                } else {
                    t.artist.clone()
                };
                (t.title.clone(), artist, s.current == Some(ti), Some(t.album_idx))
            }
        };

        cards::card(g, hdc, &cards::Card {
            x, y, w: cw,
            label: &label, sub: &sub_label,
            cover: cover_ai.and_then(|ai| s.covers.get(&ai)),
            playing, hover,
            // 只有悬停的那张跟着 card_scale 缓动，其余恒为 1.0
            scale: if hover { s.card_scale } else { 1.0 },
            pressed: s.pressed_card == Some(slot),
            anim: s.anim,
        });
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, top, view_h, scroll, s.grid_max_scroll(l), s.grid_content_h(l),
                   s.scroll_fade);
    draw_az_rail(g, hdc, s, l, s.view, true);
}

/// 列标题。单独提出来是因为它必须在行的**之后**画，才能当地道的吸顶表头。
pub(crate) unsafe fn draw_table_header(hdc: HDC, top: f32, tx: f32, ax: f32, alx: f32, right: f32) {
    // 表头带高 38（table_top → list_top），文字落在**带的正中** top+19；
    // 水平方向与列内容同起点（时长右对齐），与行首字严格对齐
    let cy = top + 19.0;
    text_center_y(hdc, "歌曲", tx as f32, cy, c_faint(), 11, 500);
    text_center_y(hdc, "歌手", ax as f32, cy, c_faint(), 11, 500);
    text_center_y(hdc, "专辑", alx as f32, cy, c_faint(), 11, 500);
    text_right_center_y(hdc, "时长", right as f32, cy, c_faint(), 11, 500);
    // 表头底 1px 细线：不画的话表头与首行之间只有空白，滚动时容易看串行
    let x0 = tx - 38.0;
    fill_rect_gdi(hdc, x0 as i32, (top + 34.0) as i32,
                  (right - x0) as i32 + 4, 1, rgb(blend(th().page, th().ink, 0.12)));
}

/// Flat table used by every song list. Only the rows inside the viewport are
/// drawn: 100 tracks cost the same as 8. The header is painted last on an opaque
/// strip, so a scrolled row can never bleed through it.
pub(crate) unsafe fn draw_table(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, top: f32) {
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.main_x + 4.0;
    // 行高亮只画到 A-Z 栏左侧，别让色块压在字母上
    let w = l.content_right() + 6.0 - x0;

    let list_top = top + 38.0;
    // 视口底 = 卡片底 - 8；不再 `.max(60)`。硬撑会让短窗口下的行越过卡片底边。
    let view_h = ((l.main_y + l.main_h - 8.0) - list_top).max(0.0);
    // 行高不再统一（歌手分组会插入 34px 标题行），总高与定位全部走行表
    let content = s.rows_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll).round();

    if s.rows.is_empty() {
        draw_table_header(hdc, top, tx, ax, alx, right);
        let msg = match s.view {
            View::Recent => "还没有播放记录",
            View::Liked => "还没有收藏，点任意一行右边的红心",
            _ => "还没有音乐，点左下角「设置」添加文件夹",
        };
        text(hdc, msg, (l.main_x + 4.0) as i32, (list_top + 20.0) as i32,
             c_mute(), 13, 400);
        return;
    }

    // 行在两侧都裁到 list_top：GDI+ 管高亮块，DC 区域管文字
    let clip = scroll::main_clip(g, hdc, l, list_top, view_h);
    let mut i = s.row_at(scroll);
    while i < s.rows.len() {
        let y = list_top + s.row_top(i) - scroll;
        if y > list_top + view_h { break; }
        let next_y = if i + 1 < s.rows.len() { s.row_top(i + 1) } else { s.rows_h };
        let h = (next_y - s.row_top(i)).max(1.0);

        // 歌手分组标题：一行细分隔线 + 歌手名 + 曲目数，不参与选中/播放
        let ti = match s.rows[i] {
            Row::Header(gi) => {
                let (name, count) = &s.artist_groups[gi];
                let cy = y + h * 0.5;
                fill_round(g, x0 + 6.0, y + h - 1.0, w - 12.0, 1.0, 0.5, hov(12));
                let name_s = ellipsize(hdc, name, 12, 700, 260);
                let nw = text_w(hdc, &name_s, 12, 700) as f32;
                text_center_y(hdc, &name_s, (x0 + 14.0) as f32, cy, c_text(), 12, 700);
                text_center_y(hdc, &format!("{} 首", count), (x0 + 24.0 + nw) as f32, cy,
                              c_faint(), 10, 400);
                i += 1;
                continue;
            }
            Row::Track(ti) => ti,
        };

        track_row(g, hdc, &TrackRow {
            track: &s.tracks[ti],
            y, h,
            cols: (tx, ax, alx, right),
            x0, w,
            cur: Some(ti) == s.current,
            hover: s.hover_row == Some(i),
            picked: s.selected == Some(ti) || s.sel.contains(&ti),
            held: s.pressed_row == Some(i),
            liked: s.is_liked(ti),
            icon: match s.view {
                // 歌单页：行尾是「移出」
                View::Playlist(_) => RowIcon::Remove,
                // 添加页：已在单里是 ✓，不在是 ＋
                View::PlaylistAdd(pi) => if s.in_playlist(pi, ti) {
                    RowIcon::Check
                } else {
                    RowIcon::Add
                },
                _ => RowIcon::Heart,
            },
            // 行首缩略图：复用已缓存的 160px 封面，缩到 30px 直出，不额外解码
            cover: s.covers.get(&s.tracks[ti].album_idx),
        });
        i += 1;
    }
    clip_end(g, hdc, clip);

    // 吸顶的歌手标题：滚到组中间时，组名钉在列表顶部（被表头压住的部分不画）
    if !s.artist_groups.is_empty() {
        let cur = s.row_at(scroll);
        let mut hdr: Option<(usize, usize)> = None;
        for r in (0..=cur.min(s.rows.len().saturating_sub(1))).rev() {
            if let Row::Header(gi) = s.rows[r] { hdr = Some((r, gi)); break; }
        }
        if let Some((r, gi)) = hdr {
            // 这一组的标题本身还完整露在顶部时就不用重复钉一层
            if list_top + s.row_top(r) - scroll < list_top - 1.0 {
                let (name, count) = &s.artist_groups[gi];
                let (ph, pw) = (HEADER_H - 2.0, w);
                fill_round(g, x0, list_top, pw, ph, 8.0, ga(255, th().page));
                let cy = list_top + ph * 0.5;
                let name_s = ellipsize(hdc, name, 12, 700, 260);
                let nw = text_w(hdc, &name_s, 12, 700) as f32;
                text_center_y(hdc, &name_s, (x0 + 14.0) as f32, cy, c_text(), 12, 700);
                text_center_y(hdc, &format!("{} 首", count), (x0 + 24.0 + nw) as f32, cy,
                              c_faint(), 10, 400);
                fill_round(g, x0 + 6.0, list_top + ph - 1.0, pw - 12.0, 1.0, 0.5, hov(12));
            }
        }
    }

    // 表头最后画：不透明底 + 常驻，行不会穿透。
    // 底必须是**同一份全窗渐变**，否则会在渐变背景上盖出一条色带。
    if s.bg_c1 != 0 {
        fill_grad_region(g, l.w, l.h, s.bg_c1, s.bg_c2,
                         l.main_x - 4.0, top - 6.0, l.main_w + 8.0, 46.0);
    } else {
        fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                      l.main_w as i32 + 8, 46, c_page());
    }
    draw_table_header(hdc, top, tx, ax, alx, right);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content, s.scroll_fade);
}

/// 队列页专用列表：直接遍历 `queue_display()`。
/// 不读 `order` / `rows`，彻底切断"搜索播放 32 首、进队列页变 241 首"的污染路径。
pub(crate) unsafe fn draw_queue_table(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let top = l.table_top(View::Queue);
    let list_top = top + 38.0;
    let view_h = ((l.main_y + l.main_h - 8.0) - list_top).max(0.0);
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.main_x + 4.0;
    let w = l.content_right() + 6.0 - x0;

    let list = s.queue_display();
    let content = list.len() as f32 * l.row_h;
    let max = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max).round();

    if list.is_empty() {
        draw_table_header(hdc, top, tx, ax, alx, right);
        draw_empty_state(g, hdc, s, l, "队列是空的",
            "在任意列表点「播放全部」，就会生成待播队列", false);
        return;
    }

    // 页头右侧「清空队列」：与弹窗同一个动作（id 65 / 64）
    let clb = l.queue_page_clear_btn();
    let clhot = s.hover_btn == 65;
    let clfill = control_fill(clhot, s.pressed_btn == 65);
    if clfill != 0 {
        fill_round(g, clb.left as f32, clb.top as f32, (clb.right - clb.left) as f32,
                   (clb.bottom - clb.top) as f32, 15.0, clfill);
    }
    text_center_y(hdc, "清空队列", (clb.left + clb.right) as f32 * 0.5,
                  (clb.top + clb.bottom) as f32 * 0.5,
                  if clhot { c_text() } else { c_mute() }, 11, 400);

    let clip = scroll::main_clip(g, hdc, l, list_top, view_h);
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= list.len() { break; }
        let ti = list[i];
        let Some(t) = s.tracks.get(ti) else { continue };
        let y = list_top + i as f32 * l.row_h - scroll;
        if y > list_top + view_h + 4.0 || y + l.row_h < list_top - 4.0 { continue; }

        let cur = Some(ti) == s.current;
        let hover = s.hover_row == Some(i);
        let picked = s.selected == Some(ti);
        let held = s.pressed_row == Some(i);
        row_backdrop(g, x0, y, w, l.row_h, cur, held, picked, hover);
        let mid = (y + l.row_h * 0.5) as i32;
        if cur {
            fill_round(g, x0 + 14.0, mid as f32 - 3.0, 6.0, 6.0, 3.0, g_accent());
        } else {
            text_center_y(hdc, &format!("{}", i + 1), x0 + 14.0, mid as f32,
                          c_faint(), 11, 400);
        }
        let name = ellipsize(hdc, &t.title, 13, if cur { 600 } else { 400 },
                             ((ax - tx - 12.0) as i32).max(24));
        text_center_y(hdc, &name, tx, mid as f32,
                      if cur { c_accent() } else { c_text2() }, 13,
                      if cur { 600 } else { 400 });
        let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
        let artist = ellipsize(hdc, &artist, 11, 400, ((alx - ax - 12.0) as i32).max(24));
        text_center_y(hdc, &artist, ax, mid as f32, c_mute(), 11, 400);
        let album = if t.album.is_empty() { "未知专辑".to_string() } else { t.album.clone() };
        let album = ellipsize(hdc, &album, 11, 400, ((right - alx - 100.0) as i32).max(24));
        text_center_y(hdc, &album, alx, mid as f32, c_mute(), 11, 400);
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right_center_y(hdc, &dur, right - 28.0, mid as f32,
                            if cur { c_accent() } else { c_mute() }, 11, 400);
        if s.is_liked(ti) {
            glyph_heart(g, right - 66.0, y + l.row_h * 0.5, 8.0, g_accent());
        }
        // 与弹窗一致的移除键：同样只在悬停 / 选中 / 正在播时出现
        if hover || picked || cur {
            text_center_y(hdc, "×", right - 8.0, mid as f32,
                          if hover { c_text() } else { c_mute() }, 13, 400);
        }
    }
    clip_end(g, hdc, clip);

    if s.bg_c1 != 0 {
        fill_grad_region(g, l.w, l.h, s.bg_c1, s.bg_c2,
                         l.main_x - 4.0, top - 6.0, l.main_w + 8.0, 46.0);
    } else {
        fill_rect_gdi(hdc, l.main_x as i32 - 4, top as i32 - 6,
                      l.main_w as i32 + 8, 46, c_page());
    }
    draw_table_header(hdc, top, tx, ax, alx, right);
    scroll::bar(g, l, list_top, view_h, scroll, max, content, s.scroll_fade);
}

pub(crate) unsafe fn draw_track_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let y = l.main_y + 8.0;
    match s.view {
        View::Album(ai) => {
            let alb = &s.albums[ai];
            // 返回键：指向左、有 hover / press、命中区 36px（旧版方向反且没反馈）
            let bb = l.album_back_btn();
            let hot = s.hover_btn == 30;
            let press = s.pressed_btn == 30;
            if hot || press {
                fill_round(g, bb.left as f32, bb.top as f32, (bb.right - bb.left) as f32,
                           (bb.bottom - bb.top) as f32, 9.0,
                           control_fill(hot, press));
            }
            glyph_chevron(g, bb.left as f32 + 17.0, bb.top as f32 + 18.0, 11.0, 1.0,
                          if hot { g_text() } else { g_dim() });
            let x0 = l.main_x + 46.0;
            let cs = 64.0;
            if let Some(c) = s.covers.get(&ai) {
                c.paint(g, x0, y, cs, 10.0);
            } else {
                fill_round(g, x0, y, cs, cs, COVER_RADIUS, hov(th().chip_a));
            }
            let tx = (x0 + cs + 16.0) as i32;
            let name = ellipsize(hdc, &alb.name, 20, 700,
                                 (l.main_x + l.main_w - 138.0) as i32 - tx);
            text(hdc, &name, tx, y as i32 + 6, c_text(), 20, 700);
            text(hdc, &format!("{}  ·  {} 首", alb.artist, alb.tracks.len()),
                 tx, y as i32 + 38, c_dim(), 11, 400);

            // 宽度写死 104，文字用省略号兜底：测量放不进布局层，就别让布局和绘制各算一遍
            let pw = 104.0;
            let px = l.content_right() - pw;
            fill_round(g, px, y + 14.0, pw, 34.0, 17.0,
                       if s.pressed_btn == 4 { ga(200, th().accent) }
                       else if s.hover_btn == 4 { ga(255, th().accent) } else { g_accent() });
            glyph_play(g, px + 23.0, y + 31.0, 11.0, ga(255, th().on_accent));
            let label = ellipsize(hdc, "播放全部", 11, 600, (pw - 44.0) as i32);
            text_center_y(hdc, &label, (px + 38.0) as f32, y + 31.0,
                          rgb(th().on_accent), 11, 600);
        }
        View::AllSongs => draw_library_header(g, hdc, s, l, "全部歌曲",
                                              &format!("{} 首歌", s.tracks.len())),
        // 歌手总览走自己的页面（一行一位歌手），不会走到这里
        View::Artists => return,
        View::Queue => {
            draw_library_header(g, hdc, s, l, "播放队列",
                &format!("{} 首 · 待播 {} 首", s.queue_display().len(), s.queue_remaining()));
            // 队列页走专用绘制：直接遍历 queue_display()，不碰 order / rows
            draw_queue_table(g, hdc, s, l);
            return;
        }
        View::Recent => draw_library_header(g, hdc, s, l, "最近播放",
                                            &format!("{} 首", s.recent.len())),
        View::Liked => draw_library_header(g, hdc, s, l, "我喜欢",
                                            &format!("{} 首", s.order.len())),
        View::Library => {
            let title = s.library_title();
            draw_library_header(g, hdc, s, l, &title,
                &format!("{} 张专辑  ·  {} 首歌", s.album_order.len(), s.order.len()))
        }
        View::Artist(ai) => {
            let who = s.artists.get(ai).map(|(n, _)| n.clone()).unwrap_or_default();
            let albums = s.album_order
                .iter()
                .filter(|&&ai2| norm_artist(&s.albums[ai2].artist) == who)
                .count();
            pl_head(g, hdc, s, l, &who,
                    &format!("{} 首 · {} 张专辑", s.order.len(), albums), true);
            pl_pill(g, hdc, l.pl_play_all_btn(), "播放全部",
                    s.hover_btn == 41, s.pressed_btn == 41, true);
        }
        View::Playlist(pi) => {
            let name = s.playlist_name(pi).to_string();
            pl_head(g, hdc, s, l, &name,
                    &format!("{} 首 · 顺序就是播放顺序", s.order.len()), true);
            pl_pill(g, hdc, l.pl_play_all_btn(), "播放全部",
                    s.hover_btn == 41, s.pressed_btn == 41, true);
            pl_pill(g, hdc, l.pl_add_btn(), "添加歌曲",
                    s.hover_btn == 42, s.pressed_btn == 42, false);
            pl_pill(g, hdc, l.pl_rename_btn(), "重命名",
                    s.hover_btn == 43, s.pressed_btn == 43, false);
        }
        View::PlaylistAdd(pi) => {
            let name = s.playlist_name(pi).to_string();
            pl_head(g, hdc, s, l, "添加歌曲",
                    &format!("点行尾 ＋ 加入「{}」，再点一次 ✓ 移出", name), true);
            pl_pill(g, hdc, l.pl_done_btn(), "完成",
                    s.hover_btn == 45, s.pressed_btn == 45, false);
        }
        View::Settings => return,
        // 歌单总览走自己的页面，不会走到这里
        View::Playlists => return,
        // 专辑总览走自己的列表 / 宫格，不会走到这里
        View::Albums => return,
    }
    if s.order.is_empty() {
        match s.view {
            View::Library => draw_empty_library(g, hdc, s, l),
            View::Liked => draw_empty_state(g, hdc, s, l, "还没有收藏",
                "点任意一首歌右边的红心，就会收进这里", false),
            View::Queue => draw_empty_state(g, hdc, s, l, "队列是空的",
                "在任意列表点「播放全部」，就会生成待播队列", false),
            View::Recent => draw_empty_state(g, hdc, s, l, "还没有播放记录",
                "播放任意一首歌，这里就会出现最近听过的曲目", false),
            View::Artists => draw_empty_state(g, hdc, s, l, "曲库里没有歌手信息",
                "点左下角「设置」添加带歌手标签的音乐文件夹", false),
            View::Artist(_) => draw_empty_state(g, hdc, s, l, "这位歌手没有曲目",
                "可能是标签里只有合作署名，回「歌手」换一位试试", false),
            View::Playlist(_) => draw_empty_state(g, hdc, s, l, "歌单还是空的",
                "点右上角「添加歌曲」，把曲库里的歌加进来", false),
            View::PlaylistAdd(_) => draw_empty_state(g, hdc, s, l, "曲库是空的",
                "先去左下角「设置」添加音乐文件夹", false),
            _ => {
                draw_table(g, hdc, s, l, l.table_top(s.view));
                draw_az_rail(g, hdc, s, l, s.view, false);
            }
        }
        return;
    }
    draw_table(g, hdc, s, l, l.table_top(s.view));
    draw_az_rail(g, hdc, s, l, s.view, false);
}

/// 专辑总览的列表布局：缩略图 + 专辑名 + 歌手 + 曲目数。宫格和它共用同一份
/// `album_order`，所以两种布局之间切换不会换数据。
pub(crate) unsafe fn draw_album_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    draw_library_header(g, hdc, s, l, "专辑",
                        &format!("{} 张专辑  ·  {} 首歌", s.album_order.len(), s.tracks.len()));
    if s.album_order.is_empty() {
        draw_empty_state(g, hdc, s, l, "还没有专辑", "曲库里还没有带专辑标签的 FLAC", false);
        return;
    }

    let top = l.table_top(View::Albums);
    let list_top = top + 38.0;
    // 视口底 = 卡片底 - 4；不再 `.max(60)`。硬撑 60 会让短窗口下的行越过卡片底边。
    let view_h = ((l.main_y + l.main_h - 8.0) - list_top).max(0.0);
    let content = s.album_order.len() as f32 * l.row_h;
    let max_scroll = (content - view_h).max(0.0);
    let scroll = s.scroll_list.clamp(0.0, max_scroll).round();

    let clip = scroll::main_clip(g, hdc, l, list_top, view_h);

    let x0 = l.main_x + 4.0;
    // 行高亮只画到 A-Z 栏左侧，别让色块压在字母上
    let w = l.content_right() + 6.0 - x0;
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= s.album_order.len() { break; }
        let ai = s.album_order[i];
        let Some(a) = s.albums.get(ai) else { continue };
        let y = list_top + i as f32 * l.row_h - scroll;
        let hover = s.hover_card == Some(i);
        let press = s.pressed_card == Some(i);
        // 专辑行与歌曲行共用同一套四级权重
        row_backdrop(g, x0, y, w, l.row_h, false, press, false, hover);
        // 列表一律不带封面：视觉浏览交给宫格，列表保持纯文字（省内存、滚动更快）
        let tx = x0 + 14.0;
        let name = ellipsize(hdc, &a.name, 13, 600, (l.main_x + l.main_w - 210.0) as i32 - tx as i32);
        text(hdc, &name, tx as i32, (y + 12.0) as i32, c_text2(), 13, 600);
        let artist = ellipsize(hdc, &a.artist, 11, 400, (l.main_x + l.main_w - 210.0) as i32 - tx as i32);
        text(hdc, &artist, tx as i32, (y + 32.0) as i32, c_mute(), 11, 400);
        let n = format!("{} 首", a.tracks.len());
        text_right(hdc, &n, l.content_right() as i32, (y + 20.0) as i32, c_mute(), 11, 400);
    }
    clip_end(g, hdc, clip);

    if s.bg_c1 != 0 {
        fill_grad_region(g, l.w, l.h, s.bg_c1, s.bg_c2,
                         l.main_x - 4.0, top - 6.0, l.main_w + 8.0, 46.0);
    } else {
        fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                      l.main_w as i32 + 8, 46, c_page());
    }
    // 表头与行首字同一条竖线（行文字从 x0+14 开始）
    let (_tx, _ax, _alx, right) = l.cols();
    let hx = l.main_x + 4.0 + 14.0;
    text_center_y(hdc, "专辑", hx, top + 18.0, c_mute(), 10, 600);
    text_right_center_y(hdc, "曲目", right as f32, top + 18.0, c_mute(), 10, 600);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content, s.scroll_fade);
    draw_az_rail(g, hdc, s, l, View::Albums, false);
}
