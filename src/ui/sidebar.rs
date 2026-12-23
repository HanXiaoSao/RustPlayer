//! 侧栏：品牌 + 导航（首页/歌手/专辑/播放队列）+ 歌单列表（可折叠）+ 文件夹（可折叠）。
//!
//! 设计稿风格：深色侧栏底、选中项 active 底 + accent 图标、行高 36。
//! 纯文字 + 系统图标字体，无彩色圆点。
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT};
use crate::render::gfx::{draw_icon, fill_round, label, text_center_y, text_w};
use crate::layout::{rect_hit, Layout};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, c_text2, g_accent, g_hover_bg, g_line, g_mute, g_sel_bg, g_side, g_text,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::Hit;

fn nav_active(s: &State, i: usize) -> bool {
    match i {
        0 => matches!(s.view, View::Library | View::AllSongs),
        1 => matches!(s.view, View::Artists | View::Artist(_)),
        2 => matches!(s.view, View::Albums | View::Album(_)),
        _ => s.view == View::Queue,
    }
}

/// 组内一行：图标 + 文字 + 可选计数/副标题，右侧可选小箭头。
#[allow(clippy::too_many_arguments)]
unsafe fn side_row(
    g: *mut c_void, hdc: HDC, r: RECT, icon: Option<Icon>, dot: Option<(u8, u8, u8)>,
    title: &str, meta: &str, active: bool, hover: bool, show_chevron: bool,
    fs: i32, icon_sz: f32, meta_fs: i32,
) {
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if active {
        fill_round(g, x, y, w, h, R_MD, g_sel_bg());
    } else if hover {
        fill_round(g, x, y, w, h, R_MD, g_hover_bg());
    }
    let cy = y + h * 0.5;
    // 设计稿 `.nav{padding:0 12px;gap:12px}`：图标 16 在 12..28，文字从 12+16+12 = 40 起
    let tx = if icon.is_some() || dot.is_some() { x + 40.0 } else { x + 12.0 };
    if let Some(ic) = icon {
        draw_icon(g, hdc, ic, x + 12.0 + icon_sz * 0.5, cy, icon_sz,
                  if active { g_accent() } else { g_mute() });
    }
    if let Some((tr, tg, tb)) = dot {
        fill_round(g, x + 15.5, cy - 4.5, 9.0, 9.0, 4.5, crate::theme::argb(255, tr, tg, tb));
    }
    let avail = (x + w - tx - if meta.is_empty() { 10.0 } else { 52.0 }).max(20.0);
    label(hdc, title, tx, cy, avail,
          if active { c_text() } else { c_text2() },
          fs, if active { W_SEMI } else { W_REG });
    if !meta.is_empty() {
        let mw = text_w(hdc, meta, meta_fs, W_REG) as f32;
        text_center_y(hdc, meta, x + w - 12.0 - mw, cy, c_mute(), meta_fs, W_REG);
    }
    if show_chevron {
        draw_icon(g, hdc, Icon::ChevronRight, x + w - 14.0, cy, 12.0, g_mute());
    }
}

pub(crate) unsafe fn draw_sidebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    // 侧栏底 + 右缘 1px 分割线
    fill_round(g, l.side_x, l.side_y, l.side_w, l.side_h, 0.0, g_side());
    fill_round(g, l.side_x + l.side_w - 1.0, l.side_y, 1.0, l.side_h, 0.0, g_line());

    // 品牌：渐变方形 Logo + 名称 + 副标题
    let b = l.side_brand();
    let (bx, by) = (b.left as f32, b.top as f32);
    crate::render::gfx::fill_round_grad(g, bx, by, 34.0, 34.0, 10.0,
        crate::theme::g_accent(), crate::theme::g_accent2());
    draw_icon(g, hdc, Icon::Disc, bx + 17.0, by + 17.0, 19.0,
              crate::theme::g_on_accent());
    text_center_y(hdc, "RustPlayer", bx + 45.0, by + 11.0, c_text(), F_LG + 1, W_BOLD);
    text_center_y(hdc, "你的音乐，你的节奏", bx + 45.0, by + 26.0, c_mute(), F_10, W_REG);

    // 分组标签：设计稿 `.navgroup{padding:0 12px;margin:14px 0 8px}`
    label(hdc, "发现", l.side_x + 26.0, l.side_y + 99.0, 80.0, c_mute(), F_10, W_SEMI);

    // 主导航 4 项
    let icons_arr = [Icon::Home, Icon::Person, Icon::Disc, Icon::Playlist];
    let names = ["首页", "歌手", "专辑", "播放队列"];
    for i in 0..4 {
        let r = l.nav_rect(i);
        let meta = if i == 3 { format!("{}", s.queue_display().len()) } else { String::new() };
        side_row(g, hdc, r, Some(icons_arr[i]), None, names[i], &meta,
                 nav_active(s, i), s.hover_nav == i as u8 + 1, false,
                 F_MD, 16.0, F_XS);
    }

    // 歌单折叠头
    let ph = l.playlist_head_rect();
    let ph_hot = s.hover_btn == ids::PLAYLISTS_FOLD;
    let (px, py) = (ph.left as f32, ph.top as f32);
    if ph_hot { fill_round(g, px, py, (ph.right - ph.left) as f32, (ph.bottom - ph.top) as f32, 6.0, g_hover_bg()); }
    let pcy = py + (ph.bottom - ph.top) as f32 * 0.5;
    // 设计稿 `.fold-head{padding:6px 12px;gap:6px}`：箭头 12 在 12..24，文字从 12+12+6 = 30 起
    draw_icon(g, hdc, if s.cfg.playlists_open { Icon::ChevronDown } else { Icon::ChevronRight },
              px + 12.0 + 6.0, pcy, 12.0, g_mute());
    label(hdc, "歌单列表", px + 30.0, pcy, 120.0, c_mute(), F_10, W_SEMI);
    // 新建歌单：折叠头右缘的小「＋」（否则没有歌单时无法创建）
    let plus_hot = s.hover_btn == ids::PL_NEW;
    if plus_hot {
        fill_round(g, ph.right as f32 - 28.0, py + 3.0, 24.0, 26.0, 6.0, g_hover_bg());
    }
    draw_icon(g, hdc, Icon::Plus, ph.right as f32 - 16.0, pcy, 13.0,
              if plus_hot { g_text() } else { g_mute() });

    if s.cfg.playlists_open {
        let cap = l.playlist_rows_capacity();
        let n = s.cfg.playlists.len().min(cap);
        if n == 0 {
            label(hdc, "还没有歌单", px + 22.0, ph.bottom as f32 + 18.0, 150.0, c_mute(), F_XS, W_REG);
        }
        for i in 0..n {
            let r = l.playlist_row(i);
            let hover = s.hover_side_pl == Some(i);
            let pl = &s.cfg.playlists[i];
            let cnt = pl.tracks.len().to_string();
            side_row(g, hdc, r, None, Some(crate::theme::playlist_tone(pl.tone)),
                     &pl.name, &cnt, false, hover, false, F_SM, 15.0, F_10);
        }
    }

    // 文件夹折叠头
    let fh = l.folder_head_rect_at(s.cfg.playlists_open, s.cfg.playlists.len());
    let fh_hot = s.hover_btn == ids::FOLDERS_FOLD;
    let (fx, fy) = (fh.left as f32, fh.top as f32);
    if fh_hot { fill_round(g, fx, fy, (fh.right - fh.left) as f32, (fh.bottom - fh.top) as f32, 6.0, g_hover_bg()); }
    let fcy = fy + (fh.bottom - fh.top) as f32 * 0.5;
    draw_icon(g, hdc, if s.cfg.folders_open { Icon::ChevronDown } else { Icon::ChevronRight },
              fx + 12.0 + 6.0, fcy, 12.0, g_mute());
    label(hdc, "文件夹", fx + 30.0, fcy, 120.0, c_mute(), F_10, W_SEMI);

    if s.cfg.folders_open {
        let cap = l.folder_rows_capacity_at(fh);
        for (i, (dir, name, tracks)) in s.folder_groups().iter().take(cap).enumerate() {
            let r = l.folder_row_at(fh, i);
            let active = s.folder_filter.as_deref() == Some(dir.as_str());
            let hover = s.hover_nav_folder == Some(i);
            // 设计稿文件夹行右侧带曲目数 `.pl .n`
            let count = tracks.len().to_string();
            side_row(g, hdc, r, Some(Icon::Folder), None, name, &count, active, hover, false,
                     F_SM, 15.0, F_10);
        }
    }
}

pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    for i in 0..4 {
        if rect_hit(&l.nav_rect(i), x, y) { h.nav = i as u8 + 1; }
    }
    let ph = l.playlist_head_rect();
    if x >= ph.right as f32 - 30.0 && rect_hit(&ph, x, y) {
        h.btn = ids::PL_NEW;
    } else if rect_hit(&ph, x, y) {
        h.btn = ids::PLAYLISTS_FOLD;
    }
    if s.cfg.playlists_open {
        let n = s.cfg.playlists.len().min(l.playlist_rows_capacity());
        for i in 0..n {
            if rect_hit(&l.playlist_row(i), x, y) { h.pl_item = Some(i); }
        }
    }
    let fh = l.folder_head_rect_at(s.cfg.playlists_open, s.cfg.playlists.len());
    if rect_hit(&fh, x, y) { h.btn = ids::FOLDERS_FOLD; }
    if s.cfg.folders_open {
        let n = s.folder_groups().len().min(l.folder_rows_capacity_at(fh));
        for i in 0..n {
            if rect_hit(&l.folder_row_at(fh, i), x, y) { h.nav_folder = Some(i); }
        }
    }
}
