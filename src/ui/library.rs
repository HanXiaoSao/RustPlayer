//! 曲库一族：歌曲表 / 专辑列表 / 队列页 与列表区派发。
//!
//! 宫格视图已砍掉（只剩列表），原来那一整套卡片排版、命中与滚动都从这里删除。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{Layout, HEADER_H};
use crate::state::{norm_artist, Row, State, View};
use crate::ui::list::{row_backdrop, track_row, RowIcon, TrackRow};
use crate::ui::playlists::{pl_head, pl_pill};
use crate::ui::scroll;

use crate::render::gfx::{
    clip_end, draw_icon, ellipsize, fill_rect_gdi, fill_round, label, label_right, label_top,
    text, text_center_y, text_right, text_right_center_y, text_w,
    COVER_RADIUS,
};
use crate::theme::scale::{F_MD, F_XS, W_MED, W_REG, W_SEMI};
use crate::theme::{
    c_dim, c_faint, c_mute, c_page, c_text, control_fill, g_dim, g_hover_bg, g_text,
    ga, hov, th,
};

use crate::ui::content::{
    draw_az_rail, draw_empty_library, draw_empty_state, draw_library_header,
};
use crate::ui::ids;

/// 列标题。单独提出来是因为它必须在行的**之后**画，才能当地道的吸顶表头。
pub(crate) unsafe fn draw_table_header(hdc: HDC, top: f32, tx: f32, ax: f32, alx: f32, right: f32) {
    // 表头带高 38（table_top → list_top），文字落在**带的正中** top+19；
    // 水平方向与列内容同起点（时长右对齐），与行首字严格对齐
    let cy = top + 19.0;
    text_center_y(hdc, "歌曲", tx, cy, c_mute(), 11, 500);
    text_center_y(hdc, "歌手", ax, cy, c_mute(), 11, 500);
    text_center_y(hdc, "专辑", alx, cy, c_mute(), 11, 500);
    text_right_center_y(hdc, "时长", right, cy, c_mute(), 11, 500);
    // 表头底 1px 细线：与行分隔同色，滚动时不容易看串行
    let x0 = tx - 92.0;
    fill_rect_gdi(hdc, x0 as i32, (top + 34.0) as i32,
                  (right - x0) as i32 + 4, 1, crate::theme::c_line());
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
                text_center_y(hdc, &name_s, x0 + 14.0, cy, c_text(), 12, 700);
                text_center_y(hdc, &format!("{} 首", count), x0 + 24.0 + nw, cy,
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
            icon: match s.view {
                // 歌单页：行尾是「移出」
                View::Playlist(_) => RowIcon::Remove,
                // 添加页：已在单里是 ✓，不在是 ＋
                View::PlaylistAdd(pi) => if s.in_playlist(pi, ti) {
                    RowIcon::Check
                } else {
                    RowIcon::Add
                },
                _ => RowIcon::None,
            },
            // 列表行首序号：与当前视图的顺序一致（分组标题行有独立的 0 序号，不会被播到）
            index: s.row_ord.get(i).copied().unwrap_or(0),
            thumb: s.albums.get(s.tracks[ti].album_idx)
                .and_then(|a| s.cache.thumbs.get(&a.key)),
        });
        i += 1;
    }
    clip_end(g, hdc, clip);

    // 底部渐隐遮罩（§2.3.4）：最后 24px 用几条 page 色带把行"溶"进背景。
    // 内容不足一屏、或已经滚到底时不画（否则空列表底下也糊一条）。
    if max_scroll > 0.5 && scroll < max_scroll - 0.5 {
        let fb = list_top + view_h;
        let steps = 6;
        let fh = 4.0;
        for k in 0..steps {
            let a = ((k + 1) as u8 * 7).min(60); // 7 → 42，越往下越不透明
            let yy = fb - (steps - k) as f32 * fh;
            fill_round(g, l.main_x, yy, l.main_w, fh, 0.0, ga(a, th().page));
        }
    }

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
                text_center_y(hdc, &name_s, x0 + 14.0, cy, c_text(), 12, 700);
                text_center_y(hdc, &format!("{} 首", count), x0 + 24.0 + nw, cy,
                              c_faint(), 10, 400);
                fill_round(g, x0 + 6.0, list_top + ph - 1.0, pw - 12.0, 1.0, 0.5, hov(12));
            }
        }
    }

    // 表头最后画：不透明底 + 常驻，行不会穿透。
    // 底必须是**同一份全窗渐变**，否则会在渐变背景上盖出一条色带。
    fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                  l.main_w as i32 + 8, 46, c_page());
    draw_table_header(hdc, top, tx, ax, alx, right);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content, s.scroll_fade, s.scroll_hover);
}

/// 队列页专用列表：直接遍历 `queue_display()`。
/// 不读 `order` / `rows`，彻底切断"搜索播放 32 首、进队列页变 241 首"的污染路径。
pub(crate) unsafe fn draw_queue_table(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let top = l.table_top(View::Queue);
    let list_top = top + 38.0;
    let view_h = ((l.main_y + l.main_h - 8.0) - list_top).max(0.0);
    let (tx, ax, alx, right) = l.cols();
    let x0 = l.main_x;
    let w = l.main_w;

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
    let clhot = s.hover_btn == ids::QUEUE_CLEAR_PAGE;
    let clfill = control_fill(clhot, s.pressed_btn == ids::QUEUE_CLEAR_PAGE);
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
        row_backdrop(g, x0, y, w - 44.0, l.row_h, held, picked, hover);
        let mid = (y + l.row_h * 0.5) as i32;
        let n = format!("{}", i + 1);
        let nw = text_w(hdc, &n, F_XS, W_REG) as f32;
        text_center_y(hdc, &n, x0 + 20.0 - nw * 0.5, mid as f32, c_faint(), F_XS, W_REG);
        // 队列页同样给 40px 行封面：与主列表同一套视觉语言
        let thumb = s.albums.get(t.album_idx).and_then(|a| s.cache.thumbs.get(&a.key));
        let cs = 40.0;
        if let Some(c) = thumb {
            c.paint(g, x0 + 40.0, mid as f32 - cs * 0.5, cs, 4.0);
        } else {
            fill_round(g, x0 + 40.0, mid as f32 - cs * 0.5, cs, cs, 4.0, g_hover_bg());
        }
        if cur {
            fill_round(g, x0 + 2.0, mid as f32 - 9.0, 3.0, 18.0, 1.5, ga(255, th().text));
        }
        let cy = mid as f32;
        let weight = if cur { W_SEMI } else { W_MED };
        label(hdc, &t.title, tx, cy, ax - tx - 12.0,
              c_text(), F_MD, weight);
        label(hdc, if t.artist.is_empty() { "—" } else { &t.artist }, ax, cy,
              alx - ax - 12.0, c_mute(), F_XS, W_REG);
        label(hdc, if t.album.is_empty() { "—" } else { &t.album }, alx, cy,
              right - alx - 96.0, c_mute(), F_XS, W_REG);
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        label_right(hdc, &dur, right, cy, 60.0, c_faint(), F_XS, W_REG);
        // 与弹窗一致的移除键：同样只在悬停 / 选中 / 正在播时出现
        if hover || picked || cur {
            text_center_y(hdc, "×", right - 8.0, mid as f32,
                          if hover { c_text() } else { c_mute() }, 13, 400);
        }
    }
    clip_end(g, hdc, clip);

    fill_rect_gdi(hdc, l.main_x as i32 - 4, (top - 6.0) as i32,
                  l.main_w as i32 + 8, 46, c_page());
    draw_table_header(hdc, top, tx, ax, alx, right);
    scroll::bar(g, l, list_top, view_h, scroll, max, content, s.scroll_fade, s.scroll_hover);
}

pub(crate) unsafe fn draw_track_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let y = l.main_y + 8.0;
    match s.view {
        View::Album(ai) => {
            let alb = &s.albums[ai];
            // 返回键：指向左、有 hover / press、命中区 36px（旧版方向反且没反馈）
            let bb = l.album_back_btn();
            let hot = s.hover_btn == ids::ALBUM_BACK;
            let press = s.pressed_btn == ids::ALBUM_BACK;
            if hot || press {
                fill_round(g, bb.left as f32, bb.top as f32, (bb.right - bb.left) as f32,
                           (bb.bottom - bb.top) as f32, 9.0,
                           control_fill(hot, press));
            }
            draw_icon(hdc, crate::ui::icons::CHEVRON_LEFT,
                      bb.left as f32 + 17.0, bb.top as f32 + 18.0, 14.0,
                      if hot { g_text() } else { g_dim() });
            let x0 = l.main_x + 46.0;
            let cs = 64.0;
            if let Some(c) = s.album_key_of_idx(ai).and_then(|key| s.cache.covers.get(&key)) {
                c.paint(g, x0, y, cs, 10.0);
            } else {
                fill_round(g, x0, y, cs, cs, COVER_RADIUS, hov(th().chip_a));
            }
            let tx = (x0 + cs + 16.0) as i32;
            label_top(hdc, &alb.name, tx as f32, y + 6.0,
                      l.main_x + l.main_w - 138.0 - tx as f32, c_text(), 20, 700);
            text(hdc, &format!("{}  ·  {} 首", alb.artist, alb.tracks.len()),
                 tx, y as i32 + 38, c_dim(), 11, 400);

            pl_pill(g, hdc, l.pl_play_all_btn(), "播放全部",
                    s.hover_btn == ids::ALBUM_PLAY_ALL, s.pressed_btn == ids::ALBUM_PLAY_ALL, true);
        }
        View::AllSongs => draw_library_header(g, hdc, s, l, "全部歌曲",
                                              &format!("{} 首歌", s.alive_count())),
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
                    s.hover_btn == ids::PL_PLAY_ALL, s.pressed_btn == ids::PL_PLAY_ALL, true);
        }
        View::Playlist(pi) => {
            let name = s.playlist_name(pi).to_string();
            pl_head(g, hdc, s, l, &name,
                    &format!("{} 首 · 顺序就是播放顺序", s.order.len()), true);
            pl_pill(g, hdc, l.pl_play_all_btn(), "播放全部",
                    s.hover_btn == ids::PL_PLAY_ALL, s.pressed_btn == ids::PL_PLAY_ALL, true);
            pl_pill(g, hdc, l.pl_add_btn(), "添加歌曲",
                    s.hover_btn == ids::PL_ADD, s.pressed_btn == ids::PL_ADD, false);
            pl_pill(g, hdc, l.pl_rename_btn(), "重命名",
                    s.hover_btn == ids::PL_RENAME, s.pressed_btn == ids::PL_RENAME, false);
        }
        View::PlaylistAdd(pi) => {
            let name = s.playlist_name(pi).to_string();
            pl_head(g, hdc, s, l, "添加歌曲",
                    &format!("点行尾 ＋ 加入「{}」，再点一次 ✓ 移出", name), true);
            pl_pill(g, hdc, l.pl_done_btn(), "完成",
                    s.hover_btn == ids::PL_DONE, s.pressed_btn == ids::PL_DONE, false);
        }
        View::Settings => return,
        // 歌单总览走自己的页面，不会走到这里
        View::Playlists => return,
        // 专辑总览走自己的列表 / 宫格，不会走到这里
        View::Albums => return,
    }
    if s.order.is_empty() {
        match s.view {
            View::Library | View::AllSongs => draw_empty_library(g, hdc, s, l),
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
                draw_az_rail(g, hdc, s, l, s.view);
            }
        }
        return;
    }
    draw_table(g, hdc, s, l, l.table_top(s.view));
    draw_az_rail(g, hdc, s, l, s.view);
}

/// 专辑总览的列表布局：缩略图 + 专辑名 + 歌手 + 曲目数。宫格和它共用同一份
/// `album_order`，所以两种布局之间切换不会换数据。
pub(crate) unsafe fn draw_album_list(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    draw_library_header(g, hdc, s, l, "专辑",
                        &format!("{} 张专辑  ·  {} 首歌", s.album_order.len(), s.alive_count()));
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

    let x0 = l.main_x;
    let w = l.main_w;
    let first = (scroll / l.row_h).floor() as usize;
    let count = (view_h / l.row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= s.album_order.len() { break; }
        let ai = s.album_order[i];
        let Some(a) = s.albums.get(ai) else { continue };
        let y = list_top + i as f32 * l.row_h - scroll;
        let hover = s.hover_row == Some(i);
        let press = s.pressed_row == Some(i);
        // 专辑行与歌曲行共用同一套四级权重
        row_backdrop(g, x0, y, w - 44.0, l.row_h, press, false, hover);
        // 列表一律不带封面：视觉浏览交给宫格，列表保持纯文字（省内存、滚动更快）
        let tx = x0 + 14.0;
        let w_max = l.main_x + l.main_w - 210.0 - tx;
        label_top(hdc, &a.name, tx, y + 10.0, w_max, c_text(), 13, 600);
        label_top(hdc, &a.artist, tx, y + 30.0, w_max, c_mute(), 11, 400);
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
    text_right_center_y(hdc, "曲目", right, top + 18.0, c_mute(), 10, 600);
    scroll::bar(g, l, list_top, view_h, scroll, max_scroll, content, s.scroll_fade, s.scroll_hover);
    draw_az_rail(g, hdc, s, l, View::Albums);
}
