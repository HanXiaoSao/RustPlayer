//! 左侧面板：导航、播放队列、文件夹与曲库统计。
//!
//! 扁平化之后这里**没有独立底色，也没有描边**：整块与页面同色，
//! 只靠右缘一条 1px 竖线与内容区分开。层级由「选中块（sel_bg）/ 悬停底（hover_bg）」
//! 两级承担，不再画圆角卡片。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT};
use crate::render::gfx::{
    fill_round, label, text_center_y, text_w,
    GdipCreatePen1, GdipDeletePen, GdipDrawLine,
};
use crate::layout::{Layout, rect_hit};
use crate::state::{State, View};
use crate::theme::scale::{F_MD, F_XS, R_MD, W_BOLD, W_MED, W_REG, W_SEMI};
use crate::theme::{c_dim, c_faint, c_mute, c_text, g_hover_bg, g_line, g_sel_bg, th};
use crate::ui::Hit;

fn nav_active(s: &State, i: usize) -> bool {
    matches!(
        (i, s.view),
        (0, View::Library)
            | (0, View::AllSongs)
            | (1, View::Artists)
            | (1, View::Artist(_))
            | (2, View::Albums)
            | (2, View::Album(_))
            | (3, View::Recent)
            | (4, View::Playlists)
            | (4, View::Playlist(_))
            | (4, View::PlaylistAdd(_))
    )
}

/// 一行导航：选中块 / 悬停底 / 文字。侧栏已改为纯文字导航——
/// 16px 图标行既增加绘制量，又让 40px 行高显得拥挤。
unsafe fn nav_row(g: *mut c_void, hdc: HDC, r: RECT,
                  active: bool, hover: bool, press: bool, text: &str) {
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if active {
        fill_round(g, x, y, w, h, R_MD, g_sel_bg());
    } else if hover || press {
        fill_round(g, x, y, w, h, R_MD, g_hover_bg());
    }
    let cy = y + h * 0.5;
    // 文字左缘 20：与文件夹标题、曲库统计同一条竖线
    let tx = x + 20.0;
    label(hdc, text, tx, cy, (x + w - tx - 8.0).max(24.0),
          if active { c_text() } else { c_dim() }, F_MD,
          if active { W_SEMI } else { W_MED });
}

pub(crate) unsafe fn draw_sidebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    // 唯一的分区手段：右缘 1px 竖线
    fill_round(g, l.side_x + l.side_w - 0.5, l.side_y, 1.0, l.side_h, 0.0, g_line());

    let items = ["本地音乐", "歌手", "专辑", "最近播放", "歌单"];
    for (i, name) in items.iter().enumerate() {
        let r = l.nav_rect(i);
        let active = nav_active(s, i);
        let hover = s.hover_nav == i as u8 + 1;
        let press = s.pressed_nav == i as u8 + 1;
        nav_row(g, hdc, r, active, hover, press, name);
    }

    fill_round(g, l.side_x + 16.0, l.nav_divider_y(), l.side_w - 32.0, 1.0, 0.0, g_line());

    // 播放队列：独立入口，右侧显示待播数量
    {
        let r = l.queue_nav_rect();
        let active = s.view == View::Queue;
        let hover = s.hover_nav == 7;
        let press = s.pressed_nav == 7;
        nav_row(g, hdc, r, active, hover, press, "播放队列");
        let n = s.queue_display().len();
        if n > 0 {
            let num = format!("{}", n);
            let nw = text_w(hdc, &num, F_XS, W_REG) as f32;
            text_center_y(hdc, &num, (r.right - 12) as f32 - nw,
                          (r.top + r.bottom) as f32 * 0.5, c_faint(), F_XS, W_REG);
        }
    }

    fill_round(g, l.side_x + 16.0, l.queue_divider_y(), l.side_w - 32.0, 1.0, 0.0, g_line());

    // 文件夹：标题行整行可折叠
    let hdr = l.folders_header();
    let hhot = s.hover_btn == crate::ui::ids::FOLDERS_FOLD
        || s.pressed_btn == crate::ui::ids::FOLDERS_FOLD;
    if hhot {
        fill_round(g, hdr.left as f32, hdr.top as f32, (hdr.right - hdr.left) as f32,
                   (hdr.bottom - hdr.top) as f32, R_MD, g_hover_bg());
    }
    let hcy = (hdr.top + hdr.bottom) as f32 * 0.5;
    text_center_y(hdc, "文件夹", l.side_x + 20.0, hcy, c_faint(), F_XS, W_SEMI);

    // 折叠箭头（绘制只是两段线，命中区由 layout 给）
    let tg = l.folders_toggle();
    let (tcx, tcy) = ((tg.left + tg.right) as f32 * 0.5, (tg.top + tg.bottom) as f32 * 0.5);
    let tcol = if hhot { th().text } else { th().faint };
    {
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(crate::theme::ga(255, tcol), 1.5, 2, &mut pen) == 0 && !pen.is_null() {
            if s.cfg.folders_open {
                GdipDrawLine(g, pen, tcx - 4.0, tcy - 2.0, tcx, tcy + 2.0);
                GdipDrawLine(g, pen, tcx, tcy + 2.0, tcx + 4.0, tcy - 2.0);
            } else {
                GdipDrawLine(g, pen, tcx - 2.0, tcy - 4.0, tcx + 2.0, tcy);
                GdipDrawLine(g, pen, tcx + 2.0, tcy, tcx - 2.0, tcy + 4.0);
            }
            GdipDeletePen(pen);
        }
    }

    let groups = s.folder_groups();
    if s.cfg.folders_open && groups.is_empty() {
        text_center_y(hdc, "未添加音乐文件夹", l.side_x + 16.0,
                      (hdr.top + hdr.bottom) as f32 * 0.5 + 28.0, c_faint(), F_XS, W_REG);
    }
    let shown = if s.cfg.folders_open { l.folder_rows_capacity() } else { 0 };
    for (i, (dir, name, _)) in groups.iter().take(shown).enumerate() {
        let r = l.folder_nav_rect(i);
        let active = s.folder_filter.as_deref() == Some(dir.as_str());
        let hover = s.hover_nav_folder == Some(i);
        let press = s.pressed_folder == Some(i);
        if active {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, g_sel_bg());
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, g_hover_bg());
        }
        label(hdc, name, (r.left + 20) as f32, (r.top + r.bottom) as f32 * 0.5,
              l.side_w - 56.0, if active { c_text() } else { c_mute() }, F_XS,
              if active { W_BOLD } else { W_REG });
    }

    // 曲库统计贴底（设置入口已移到顶栏）
    let n = s.alive_count();
    let stat = format!("{} 首  ·  {} 张专辑", n, s.albums.len());
    text_center_y(hdc, &stat, l.side_x + 16.0,
                  l.side_y + l.side_h - 24.0, c_faint(), F_XS, W_REG);
}

/// 侧栏命中：五项导航、播放队列、文件夹折叠头与文件夹行。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    for i in 0..5 {
        if rect_hit(&l.nav_rect(i), x, y) { h.nav = i as u8 + 1; }
    }
    if rect_hit(&l.queue_nav_rect(), x, y) { h.nav = 7; }
    if rect_hit(&l.folders_header(), x, y) { h.btn = crate::ui::ids::FOLDERS_FOLD; }
    if s.cfg.folders_open {
        for i in 0..s.folder_groups().len().min(l.folder_rows_capacity()) {
            if rect_hit(&l.folder_nav_rect(i), x, y) { h.nav_folder = Some(i); }
        }
    }
}
