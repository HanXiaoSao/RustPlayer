//! 内容区：库头、网格、列表、搜索结果、设置页、A-Z、滚动条。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{COVER_RADIUS, GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, clip_begin, clip_end, ellipse_path, ellipsize, fill_rect_gdi, fill_round, glyph_chevron, glyph_disc, glyph_heart, glyph_play, text, text_center_y, text_right, text_right_center_y, text_w};
use crate::layout::{Layout, HEADER_H, rect, rect_hit};
use crate::state::{norm_artist, GridKind, Mode, Row, SortKey, State, View};
use crate::theme::{c_accent, c_dim, c_faint, c_mute, c_page, c_text, c_text2, control_fill, g_accent, g_dim, g_mute, g_text, ga, hov, rgb, th};
use crate::ui::Hit;
use crate::ui::cards;
use crate::ui::list::{row_backdrop, track_row, RowIcon, TrackRow};
use crate::ui::playlists::{pl_head, pl_pill};
use crate::ui::scroll;

// 拆出去的页面：对外 API 保持不变，调用方仍走 `content::draw_playlists` 等
pub(crate) use crate::ui::artists::draw_artists;
pub(crate) use crate::ui::playlists::draw_playlists;

/// 库头「播放全部」：标题右侧唯一的主操作键（模式切换只在底栏，不再重复出现）。
pub(crate) unsafe fn draw_play_all(g: *mut c_void, s: &State, l: &Layout) {
    if !s.has_visible() {
        return;
    }
    let b = l.play_all_btn();
    let (bx, by) = (b.left as f32, b.top as f32);
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    let hot = s.hover_btn == 27 || s.pressed_btn == 27;
    // 静息也给一层极淡底盘：否则 13px 灰三角浮在白卡上像渲染残留
    fill_round(g, bx, by, bw, bh, 9.0,
               control_fill(hot, s.pressed_btn == 27));
    glyph_play(g, bx + bw * 0.5 + 1.0, by + bh * 0.5, 14.0,
               if hot { g_accent() } else { g_dim() });
}

/// 歌单页的胶囊键：accent 实心是主操作（播放全部），其余是描边幽灵键。
pub(crate) unsafe fn draw_library_header(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
                                title: &str, sub: &str) {
    // 标题既不能压到右侧的视图切换按钮，也不能长过原来的 164px 上限
    let title_max = ((l.toggle_btn().left as f32 - l.main_x - 16.0).clamp(80.0, 164.0)) as i32;
    let title = ellipsize(hdc, title, 22, 700, title_max.max(80));
    let sub = ellipsize(hdc, sub, 11, 400, title_max.max(80));
    text(hdc, &title, (l.main_x + 4.0) as i32,
         (l.main_y + crate::layout::HEAD_TITLE_TOP) as i32, c_text(), 22, 700);
    // 副标题与模式组、视图/排序共用同一条控制行中线
    text_center_y(hdc, &sub, (l.main_x + 4.0) as f32,
                  l.main_y + crate::layout::HEAD_ROW_TOP + crate::layout::HEAD_ROW_H * 0.5,
                  c_mute(), 11, 400);

    // 队列页没有"播放全部 / 视图切换 / 排序"：队列顺序不可被改写
    if s.view == View::Queue { return; }

    draw_play_all(g, s, l);

    // view mode toggle: four squares / three lines
    {
        let t = l.toggle_btn();
        let hot = s.hover_btn == 6;
        let press = s.pressed_btn == 6;
        fill_round(g, t.left as f32, t.top as f32, (t.right - t.left) as f32,
                   (t.bottom - t.top) as f32, 8.0,
                   control_fill(hot, press));
        let cx = (t.left + t.right) as f32 * 0.5;
        let cy = (t.top + t.bottom) as f32 * 0.5;
        let icol = if hot { g_text() } else { g_dim() };
        match s.mode {
            Mode::Grid => {
                for dy in [-1.0f32, 1.0] {
                    for dx in [-1.0f32, 1.0] {
                        fill_round(g, cx + dx * 5.0 - 2.5, cy + dy * 5.0 - 2.5, 5.0, 5.0, 1.5, icol);
                    }
                }
            }
            Mode::List => {
                for i in 0..3 {
                    fill_round(g, cx - 6.0, cy - 5.0 + i as f32 * 5.0, 12.0, 1.8, 0.9, icol);
                }
            }
        }
    }

    // sort button: current key + caret
    let b = l.sort_btn();
    let bhot = s.hover_btn == 7 || s.menu_open;
    let bpress = s.pressed_btn == 7;
    fill_round(g, b.left as f32, b.top as f32, (b.right - b.left) as f32,
               (b.bottom - b.top) as f32, 8.0,
               control_fill(bhot, bpress));
    // 常用宽度显示「排序：xxx」；窄窗只留排序值，96 宽也放得下并居中
    let key = s.sort.label();
    let label_text = if l.head_compact() { key.to_string() } else { format!("排序：{}", key) };
    // 下拉式排版：文字左对齐（左内边距 16），caret 贴右侧内边距 14。
    // 居中会让短文案离 caret 太远，看着像"文字偏左、右边空一大块"。
    let cy = (b.top + b.bottom) as f32 * 0.5;
    let label = ellipsize(hdc, &label_text, 11, 400, (b.right - 40 - b.left - 16).max(24));
    text_center_y(hdc, &label, (b.left + 16) as f32, cy,
                  if bhot { c_text() } else { c_dim() }, 11, 400);
    // caret：垂直居中于胶囊（原来固定 +13，比中心高 2px）
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(g_dim(), 1.4, 2, &mut pen) == 0 && !pen.is_null() {
        let ax = (b.right - 14) as f32;
        let ay = cy - 2.0;
        GdipDrawLine(g, pen, ax - 4.0, ay, ax, ay + 4.0);
        GdipDrawLine(g, pen, ax, ay + 4.0, ax + 4.0, ay);
        GdipDeletePen(pen);
    }
}

pub(crate) unsafe fn draw_menu(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.menu_open { return; }
    let m = l.menu_rect();
    let (mx, my) = (m.left as f32, m.top as f32);
    let (mw, mh) = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
    elevate(g, mx, my, mw, mh, 10.0, Level::Card);
    fill_round(g, mx, my, mw, mh, 10.0, ga(255, th().menu));
    for (i, key) in SortKey::all().iter().enumerate() {
        let r = l.menu_item(i);
        let hot = s.hover_menu == Some(i);
        if hot {
            // 与右键菜单同一档：静息无底、悬停 20
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 7.0, control_fill(true, false));
        }
        let active = s.sort == *key;
        text_center_y(hdc, key.label(), (r.left + 14) as f32,
                      (r.top + r.bottom) as f32 * 0.5,
                      if active { c_accent() } else if hot { c_text() } else { c_text2() },
                      11, if active { 600 } else { 400 });
        if active {
            fill_round(g, (r.left + 2) as f32, r.top as f32 + 15.0, 3.0, 3.0, 1.5,
                       g_accent());
        }
    }
}

pub(crate) unsafe fn draw_main(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.search_query.is_empty() {
        draw_search(g, hdc, s, l);
        crate::ui::selbar::draw(g, hdc, s, l);
        return;
    }
    match s.view {
        View::Settings => draw_settings(g, hdc, s, l),
        View::Playlists => draw_playlists(g, hdc, s, l),
        View::Artists => draw_artists(g, hdc, s, l),
        View::Album(_) | View::Artist(_) | View::Playlist(_) | View::PlaylistAdd(_) =>
            draw_track_list(g, hdc, s, l),
        // 歌曲库和专辑总览都支持列表 / 宫格；画什么由 GridKind 决定，
        // 不是"切了布局数据也跟着变"。
        _ => {
            if s.mode == Mode::Grid {
                draw_grid(g, hdc, s, l);
            } else if s.view == View::Albums {
                draw_album_list(g, hdc, s, l);
            } else {
                draw_track_list(g, hdc, s, l);
            }
        }
    }
    if matches!(s.view, View::Library | View::AllSongs | View::Artists
                        | View::Recent | View::Liked | View::Albums | View::Queue) {
        draw_locate(g, s, l);
    }
    // 多选浮动条画在所有列表内容之上
    crate::ui::selbar::draw(g, hdc, s, l);
    }

/// 空态：一句结论 + 一句下一步。所有列表共用，避免每个视图各画一套。
pub(crate) unsafe fn draw_empty_state(g: *mut c_void, hdc: HDC, s: &State, l: &Layout,
                                      title: &str, hint: &str, show_add: bool) {
    let mid = l.main_y + l.head_h + (l.main_h - l.head_h) * 0.5;
    let cx = l.main_x + l.main_w * 0.5;

    fill_round(g, cx - 30.0, mid - 122.0, 60.0, 60.0, 30.0, hov(th().chip_a));
    glyph_disc(g, cx, mid - 92.0, 13.0, g_mute());

    let tw = text_w(hdc, title, 17, 600) as f32;
    text(hdc, title, (cx - tw * 0.5) as i32, (mid - 46.0) as i32, c_text(), 17, 600);

    let hw = text_w(hdc, hint, 11, 400) as f32;
    text(hdc, hint, (cx - hw * 0.5) as i32, (mid - 18.0) as i32, c_mute(), 11, 400);

    if !show_add {
        return;
    }
    let b = l.empty_add_btn();
    let hot = s.hover_btn == 20;
    let press = s.pressed_btn == 20;
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    fill_round(g, b.left as f32, b.top as f32, bw, bh, bh * 0.5,
               if press { ga(190, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(236, th().accent) });
    let (pcx, pcy) = (b.left as f32 + 26.0, b.top as f32 + bh * 0.5);
    fill_round(g, pcx - 5.0, pcy - 1.0, 10.0, 2.0, 1.0, ga(255, th().on_accent));
    fill_round(g, pcx - 1.0, pcy - 5.0, 2.0, 10.0, 1.0, ga(255, th().on_accent));
    text(hdc, "添加音乐文件夹", b.left + 40, (b.top as f32 + 12.0) as i32,
         ga(255, th().on_accent), 11, 600);
}

/// Nothing scanned yet: one clear action instead of an empty grid.
pub(crate) unsafe fn draw_empty_library(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let hint = if s.folder_filter.is_some() {
        "这个文件夹里没有音乐"
    } else if s.cfg.folders.is_empty() {
        "选一个存放 FLAC 的文件夹，扫一遍就能听了"
    } else {
        "这些文件夹里没有找到 .flac 文件"
    };
    draw_empty_state(g, hdc, s, l, "还没有音乐", hint, true);
}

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
    let scroll = s.scroll_grid.clamp(0.0, s.grid_max_scroll(l));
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
    text_center_y(hdc, "歌曲", tx as f32, cy, c_mute(), 10, 600);
    text_center_y(hdc, "歌手", ax as f32, cy, c_mute(), 10, 600);
    text_center_y(hdc, "专辑", alx as f32, cy, c_mute(), 10, 600);
    text_right_center_y(hdc, "时长", right as f32, cy, c_mute(), 10, 600);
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
    let scroll = s.scroll_list.clamp(0.0, max_scroll);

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
    let mut no = s.track_no_before(i);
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
        no += 1;

        track_row(g, hdc, &TrackRow {
            track: &s.tracks[ti],
            y, h, no,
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

    // 表头最后画：不透明底 + 常驻，行不会穿透
    fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                  l.main_w as i32 + 8, 46, c_page());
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
    let scroll = s.scroll_list.clamp(0.0, max);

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

    fill_rect_gdi(hdc, l.main_x as i32 - 4, top as i32 - 6,
                  l.main_w as i32 + 8, 46, c_page());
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
    let scroll = s.scroll_list.clamp(0.0, max_scroll);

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

    fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                  l.main_w as i32 + 8, 46, c_page());
    // 表头与行首字同一条竖线（行文字从 x0+14 开始）
    let (_tx, _ax, _alx, right) = l.cols();
    let hx = l.main_x + 4.0 + 14.0;
    text_center_y(hdc, "专辑", hx, top + 18.0, c_mute(), 10, 600);
    text_right_center_y(hdc, "曲目", right as f32, top + 18.0, c_mute(), 10, 600);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content, s.scroll_fade);
    draw_az_rail(g, hdc, s, l, View::Albums, false);
}

/// Floating "jump to the playing track" button.
pub(crate) unsafe fn draw_locate(g: *mut c_void, s: &State, l: &Layout) {
    if s.current.is_none() {
        return;
    }
    let b = l.locate_btn();
    let (bx, by) = (b.left as f32, b.top as f32);
    let hot = s.hover_btn == 29;
    let press = s.pressed_btn == 29;
    elevate(g, bx, by, 34.0, 34.0, 17.0, Level::Card);
    fill_round(g, bx, by, 34.0, 34.0, 17.0,
               if press { ga(200, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(255, th().bar) });
    let (cx, cy) = (bx + 17.0, by + 17.0);
    let col = if hot { ga(255, th().on_accent) } else { g_dim() };
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(col, 1.4, 2, &mut pen) != 0 || pen.is_null() {
        return;
    }
    let p = ellipse_path(cx - 5.0, cy - 5.0, 10.0, 10.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx - 10.5, cy, cx - 6.5, cy);
    GdipDrawLine(g, pen, cx + 6.5, cy, cx + 10.5, cy);
    GdipDrawLine(g, pen, cx, cy - 10.5, cx, cy - 6.5);
    GdipDrawLine(g, pen, cx, cy + 6.5, cx, cy + 10.5);
    GdipDeletePen(pen);
}

/// Scroll whatever surface is visible so the playing track sits in the middle.
/// If a folder filter hides it, the filter is dropped first.
pub(crate) fn locate_current(s: &mut State, l: &Layout) {
    let Some(cur) = s.current else { return };
    if s.uses_grid() {
        let slot = if s.view == View::Albums {
            s.tracks.get(cur).map(|t| t.album_idx)
                .and_then(|ai| s.album_order.iter().position(|&x| x == ai))
        } else {
            s.order.iter().position(|&x| x == cur)
        };
        if let Some(slot) = slot {
            let max = s.grid_max_scroll(l);
            s.jump_grid(s.grid_card_y(slot), max);
            return;
        }
    }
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

pub(crate) const AZ_LETTERS: [&str; 27] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
    "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "#",
];

/// Which letters actually exist in what is on screen right now. 专辑页按专辑名取，
/// 其余按歌曲当前的排序键取——和画面上的文字永远一致。
/// 真正算一次的地方在 `State::refresh_order`（`rebuild_az`），这里只读缓存：
/// 原来这里是每帧对全库跑一遍拼音，`hit_az` 还按 27 个字母各跑一遍。
pub(crate) fn az_available(s: &State) -> [bool; 27] {
    s.az
}

pub(crate) unsafe fn draw_az_rail(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, view: View, grid: bool) {
    // 播放队列 / 设置页没有字母语义，别画一条点不动的灰条
    if matches!(view, View::Queue | View::Settings) { return; }
    let avail = az_available(s);
    let area = l.az_area(view, grid);
    let n = AZ_LETTERS.len();
    let h = (area.bottom - area.top) as f32;
    if h < 120.0 {
        return;
    }
    // 27 个字母要全部放得下：槽高不足时先降字号，再不够就隔一个显示
    let slot_h = h / n as f32;
    let size = if slot_h >= 17.0 { 10 } else if slot_h >= 13.0 { 9 } else { 8 };
    let step = if slot_h < 10.0 { 2 } else { 1 };
    let clip = clip_begin(g, hdc, area.left as f32, area.top as f32,
                          (area.right - area.left) as f32, h);
    let mut i = 0;
    while i < n {
        let slot = l.az_slot(area, i, n);
        let hot = s.hover_letter == Some(i) && avail[i];
        if hot {
            fill_round(g, slot.left as f32 + 2.0, slot.top as f32 + 0.5, 14.0,
                       (slot.bottom - slot.top) as f32 - 1.0, 6.0, control_fill(true, false));
        }
        let col = if !avail[i] {
            c_faint()
        } else if hot {
            c_accent()
        } else {
            c_dim()
        };
        let label = AZ_LETTERS[i];
        let tw = text_w(hdc, label, size, 600) as f32;
        // 槽内垂直居中（原来固定 +3，最后一个字母会掉到卡片圆角外）
        text_center_y(hdc, label, slot.left as f32 + 9.0 - tw * 0.5,
                      (slot.top + slot.bottom) as f32 * 0.5, col, size, 600);
        i += step;
    }
    clip_end(g, hdc, clip);
}

/// Scroll to the first card / row whose key starts with the letter; no-op when
/// the letter has no entries (the rail greys those out too).
pub(crate) fn az_jump(s: &mut State, l: &Layout, idx: usize) {
    let target = AZ_LETTERS[idx].chars().next().unwrap_or('#');

    if s.view == View::Albums {
        let Some(slot) = s.album_order.iter().position(|&ai| s.album_letter(ai) == target) else {
            return;
        };
        if s.uses_grid() {
            let max = s.grid_max_scroll(l);
            s.jump_grid(s.grid_card_y(slot), max);
        } else {
            let max = (s.album_order.len() as f32 * l.row_h
                - l.list_view_h(View::Albums)).max(0.0);
            s.jump_list(slot as f32 * l.row_h, max);
        }
        return;
    }

    if s.uses_grid() {
        let Some(pos) = s.order.iter().position(|&ti| s.letter_of(ti) == target) else {
            return;
        };
        let max = s.grid_max_scroll(l);
        s.jump_grid(s.grid_card_y(pos), max);
        return;
    }
    // 列表：歌手排序时直接落到该字母的分组标题，跳过去正好看见整组
    let Some(row) = s.row_of_letter(target) else { return };
    let max = (s.rows_h - l.list_view_h(s.view)).max(0.0);
    s.jump_list(s.row_top(row), max);
}

/// Global search results: one flat list across every folder.
/// 内容区工具栏：专辑页返回 + 播放全部、视图切换、排序、菜单。
pub(crate) fn hit_toolbar(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // 歌单三页的自有按钮：命中就 return，未命中继续往下走（行命中在后面）
    match s.view {
        View::Playlist(_) => {
            if rect_hit(&l.album_back_btn(), x, y) { h.btn = 46; return true; }
            if rect_hit(&l.pl_play_all_btn(), x, y) { h.btn = 41; return true; }
            if rect_hit(&l.pl_add_btn(), x, y) { h.btn = 42; return true; }
            if rect_hit(&l.pl_rename_btn(), x, y) { h.btn = 43; return true; }
            return false;
        }
        View::PlaylistAdd(_) => {
            if rect_hit(&l.album_back_btn(), x, y) { h.btn = 46; return true; }
            if rect_hit(&l.pl_done_btn(), x, y) { h.btn = 45; return true; }
            return false;
        }
        View::Playlists => {
            if rect_hit(&l.pl_new_btn(), x, y) { h.btn = 40; return true; }
            return false;
        }
        // 歌手详情：返回键 + 播放全部；歌手总览没有头部按钮
        View::Artist(_) => {
            if rect_hit(&l.album_back_btn(), x, y) { h.btn = 46; return true; }
            if rect_hit(&l.pl_play_all_btn(), x, y) { h.btn = 41; return true; }
            return false;
        }
        _ => {}
    }
    if let View::Album(_) = s.view {
        if rect_hit(&l.album_back_btn(), x, y) { h.btn = 30; }
        // 与 draw_track_list 的胶囊同宽同位置（104 宽，右缘对齐 content_right）
        let pill = rect(l.content_right() - 104.0, l.main_y + 22.0, 104.0, 34.0);
        if rect_hit(&pill, x, y) { h.btn = 4; }
    }

    // toolbar is only present when the header is a library header
    if !matches!(s.view, View::Album(_) | View::Settings) {
        if rect_hit(&l.toggle_btn(), x, y) { h.btn = 6; }
        else if rect_hit(&l.sort_btn(), x, y) { h.btn = 7; }
    }
    if s.menu_open {
        for i in 0..SortKey::all().len() {
            if rect_hit(&l.menu_item(i), x, y) { h.menu = Some(i); h.btn = 0; }
        }
        return true;
    }
    false
}
/// 内容区头部：「播放全部」按钮的命中（模式切换只在底栏）。
pub(crate) fn hit_mode(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // 队列页的头部操作全部禁用：队列顺序即待播顺序，不能被"播放全部/排序"改写
    if s.view == View::Queue { return false; }
    // 歌单页 / 歌手页的播放全部在 hit_toolbar（自定义胶囊或干脆没有），这里不重复接
    if matches!(s.view, View::Playlists | View::Playlist(_) | View::PlaylistAdd(_)
                            | View::Artists | View::Artist(_)) {
        return false;
    }
    // the play-all key is drawn on every content header, search results included
    if s.has_visible()
        && (!s.search_query.trim().is_empty()
            || matches!(s.view, View::Library | View::AllSongs | View::Recent
                              | View::Liked | View::Albums | View::Queue))
        && rect_hit(&l.play_all_btn(), x, y)
    {
        h.btn = 27;
        return true;
    }
    false
}
/// 搜索结果行：整行点击与行尾红心。
/// 右侧 A-Z 索引条（灰字母也吞点击）。
pub(crate) fn hit_az(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    // 队列页不画 A-Z（队列顺序不能被字母跳转打乱），命中也要一致
    if s.view == View::Queue { return false; }
    // 歌单三页也不画 A-Z：顺序就是用户添加的顺序；歌手两页的行不是歌曲，同样关掉
    if matches!(s.view, View::Playlists | View::Playlist(_) | View::PlaylistAdd(_)
                        | View::Artists | View::Artist(_)) {
        return false;
    }
    // A-Z rail hugs the right edge of the content
    {
        let area = l.az_area(s.view, s.uses_grid());
        let h_px = (area.bottom - area.top) as f32;
        if h_px > 200.0 && x >= area.left as f32 - 3.0 && x <= area.right as f32
            && y >= area.top as f32 && y < area.bottom as f32 {
            let n = AZ_LETTERS.len();
            let i = (((y - area.top as f32) / (h_px / n as f32)) as usize).min(n - 1);
            if az_available(s)[i] {
                h.letter = Some(i);
            }
            return true; // the rail swallows the click, greyed letters included
        }
    }
    false
}
/// 右下角的“定位当前歌曲”按钮。
pub(crate) fn hit_locate(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    if s.current.is_some()
        && matches!(s.view, View::Library | View::AllSongs | View::Artists
                          | View::Recent | View::Liked | View::Albums | View::Queue)
        && rect_hit(&l.locate_btn(), x, y) {
        h.btn = 29;
    }
}
/// 内容区行：空库按钮、网格卡片、列表行。卡片/行都用**槽位**下标，
/// 由调用方按 `grid_kind` / 视图解释成专辑或歌曲。
pub(crate) fn hit_rows(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    if s.view == View::Library && s.order.is_empty() {
        // empty folder, or nothing scanned at all: one button, either surface
        if rect_hit(&l.empty_add_btn(), x, y) { h.btn = 20; }
        return;
    }
    if s.view == View::Settings {
        return;
    }

    if s.uses_grid() {
        // the painter clips at grid_y; the hit test has to as well, or a click in
        // the header lands on a card that is only half scrolled into view
        let scroll = s.scroll_grid.clamp(0.0, s.grid_max_scroll(l));
        let top = l.grid_y();
        let bottom = l.grid_y() + l.grid_view_h();
        if y >= top && y <= bottom {
            for slot in 0..s.grid_len() {
                let cx = s.grid_card_x(slot);
                let cy = top + s.grid_card_y(slot) - scroll;
                if x >= cx && x < cx + l.card_w && y >= cy && y < cy + l.card_h {
                    h.card = Some(slot);
                    break;
                }
            }
        }
        return;
    }

    if s.view == View::Queue {
        // 页头「清空队列」：命中放在行之前，避免被行拦掉
        if rect_hit(&l.queue_page_clear_btn(), x, y) {
            h.btn = 65;
            return;
        }
        // 队列页专用命中：行号直接来自 queue_display()，与绘制同源
        let top = l.table_top(View::Queue) + 38.0;
        let n = s.queue_display().len();
        let max = (n as f32 * l.row_h - l.list_view_h(View::Queue)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max);
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let rel = y - top + scroll;
            if rel >= 0.0 && rel < n as f32 * l.row_h {
                let i = (rel / l.row_h) as usize;
                let (_, _, _, right) = l.cols();
                // 行尾「移除」优先级最高，其次是红心
                if x >= right - 20.0 && x <= right + 6.0 {
                    h.queue_remove = Some(i);
                } else {
                    h.row = Some(i);
                    if (x - (right - 66.0)).abs() < 15.0 { h.heart = Some(i); }
                }
            }
        }
        return;
    }

    if s.view == View::Artists {
        // 歌手总览：行高/行距与绘制共用 `pl_row*`，点一下进歌手详情
        let top = l.pl_rows_top();
        let n = s.artists.len();
        let scroll = s.scroll_list.clamp(0.0, l.pl_max_scroll(n));
        if y >= top && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            for i in 0..n {
                let mut r = l.pl_row(i);
                r.top -= scroll as i32;
                r.bottom -= scroll as i32;
                if rect_hit(&r, x, y) { h.row = Some(i); break; }
            }
        }
        return;
    }

    if s.view == View::Playlists {
        // 歌单总览：行 + 行尾删除键，和绘制用同一份 row/scroll
        let top = l.pl_rows_top();
        let n = s.cfg.playlists.len();
        let scroll = s.scroll_list.clamp(0.0, l.pl_max_scroll(n));
        if y >= top && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            for i in 0..n {
                let mut r = l.pl_row(i);
                r.top -= scroll as i32;
                r.bottom -= scroll as i32;
                if rect_hit(&r, x, y) {
                    let mut d = l.pl_delete_btn(i);
                    d.top -= scroll as i32;
                    d.bottom -= scroll as i32;
                    if rect_hit(&d, x, y) { h.btn = 44; } else { h.row = Some(i); }
                    break;
                }
            }
        }
        return;
    }

    if s.view == View::Albums {
        // 专辑列表：一行一张专辑
        let top = l.table_top(View::Albums) + 38.0;
        let max = (s.album_order.len() as f32 * l.row_h
            - l.list_view_h(View::Albums)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max);
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let i = ((y - top + scroll) / l.row_h).floor();
            if i >= 0.0 && (i as usize) < s.album_order.len() {
                h.card = Some(i as usize);
            }
        }
        return;
    }

    {
        let top = l.list_top(s.view);
        let max = (s.rows_h - l.list_view_h(s.view)).max(0.0);
        let scroll = s.scroll_list.clamp(0.0, max);
        if y >= top && y < l.main_y + l.main_h && x >= l.main_x - 4.0 && x < l.main_x + l.main_w {
            let rel = y - top + scroll;
            if rel >= 0.0 && rel < s.rows_h {
                let i = s.row_at(rel);
                // 分组标题行不可点
                if matches!(s.rows.get(i), Some(Row::Track(_))) {
                    h.row = Some(i);
                    let (_, _, _, right) = l.cols();
                    if (x - (right - 52.0)).abs() < 15.0 {
                        h.heart = Some(i);
                    }
                }
            }
        }

    }
}


// 拆出去的两页：对外 API 保持不变，调用方仍然走 `content::draw_settings` 等
pub(crate) use crate::ui::search::{draw_search, hit_search};
pub(crate) use crate::ui::settings::{draw_settings, hit_settings};
