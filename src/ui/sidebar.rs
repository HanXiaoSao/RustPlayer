//! 左侧面板：导航、文件夹列表与折叠、设置入口、曲库统计。
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::render::gfx::{
    ellipsize, fill_round, glyph_clock, glyph_disc, glyph_heart, glyph_note, glyph_person,
    glyph_queue, glyph_sliders, rounded_path, text, text_center_y, text_w,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath,
};
use crate::layout::{Layout, rect_hit};
use crate::state::{State, View};
use crate::theme::scale::{F_MD, F_XS, R_MD, W_MED, W_REG, W_SEMI};
use crate::theme::{c_dim, c_faint, c_text, control_fill, g_accent, g_dim, g_text, ga, hov, is_dark, th};
use crate::ui::Hit;

pub(crate) unsafe fn draw_sidebar(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    // 侧栏不再是不透明卡片：直接浮在全窗渐变上（Lycia 的做法）。
    // 深色主题保留一层很淡的填充，否则侧栏与内容区没有边界感。
    if is_dark() {
        fill_round(g, l.side_x, l.side_y, l.side_w, l.side_h, 16.0, ga(150, th().side));
    }
    // 1 px hairline: white-on-beige needs an edge to read as a panel
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(hov(if is_dark() { 10 } else { 22 }), 1.0, 2, &mut pen) == 0
        && !pen.is_null() {
        let p = rounded_path(l.side_x + 0.5, l.side_y + 0.5, l.side_w - 1.0, l.side_h - 1.0, 15.5);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }

    // 分组标题与下方图标列左缘共线（图标中心 side_x+28、10px 宽 → 左缘 +23）
    // 标题与导航文字同一起点（导航行 r.left+16 = side_x+26）
    text(hdc, "音乐库", (l.side_x + 26.0) as i32, (l.side_y + 16.0) as i32,
         c_dim(), F_XS, W_SEMI);

    let items = ["全部歌曲", "歌手", "专辑", "我喜欢", "最近播放", "歌单"];
    for (i, label) in items.iter().enumerate() {
        let r = l.nav_rect(i);
        let active = match (i, s.view) {
            (0, View::Library) => true,
            (0, View::AllSongs) => true,
            (1, View::Artists) => true,
            (2, View::Albums) => true,
            (2, View::Album(_)) => true,
            (3, View::Liked) => true,
            (4, View::Recent) => true,
            (5, View::Playlists) => true,
            (5, View::Playlist(_)) => true,
            (5, View::PlaylistAdd(_)) => true,
            _ => false,
        };
        let hover = s.hover_nav == i as u8 + 1;
        let press = s.pressed_nav == i as u8 + 1;
        if active {
            // 选中：accent 12% 淡底。不再画左侧竖条——它占掉内边距，首字会被压住
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, ga(30, th().accent));
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, control_fill(hover, press));
        }
        // 图标 + 文字（Apple Music 式）：图标在左、选中时变 accent
        let row_cy = (r.top + r.bottom) as f32 * 0.5;
        let icx = r.left as f32 + 16.0;
        let icol = if active { g_accent() } else { g_dim() };
        match i {
            0 => glyph_note(g, icx, row_cy, 13.0, icol),
            1 => glyph_person(g, icx, row_cy, 13.0, icol),
            2 => glyph_disc(g, icx, row_cy, 6.0, icol),
            3 => glyph_heart(g, icx, row_cy, 13.0, icol),
            4 => glyph_clock(g, icx, row_cy, 13.0, icol),
            _ => glyph_queue(g, icx, row_cy, 13.0, icol),
        }
        text_center_y(hdc, label, (r.left + 36) as f32, row_cy,
                      if active { c_text() } else { c_dim() }, F_MD,
                      if active { W_SEMI } else { W_MED });
        // 我喜欢显示数量，其余留白：数字比"我喜欢"更能说明收了多少
        if i == 3 && !s.liked.is_empty() {
            let n = format!("{}", s.liked.len());
            let nw = text_w(hdc, &n, F_XS, W_REG);
            text_center_y(hdc, &n, (r.right - 12 - nw) as f32, row_cy, c_faint(), F_XS, W_REG);
        }
    }

    fill_round(g, l.side_x + 16.0, l.nav_divider_y(), l.side_w - 32.0, 1.0, 0.5, hov(10));

    // 播放队列：独立分组，图标跟随当前播放模式（顺序 / 随机）
    {
        let r = l.queue_nav_rect();
        let active = s.view == View::Queue;
        let hover = s.hover_nav == 7;
        let press = s.pressed_nav == 7;
        if active {
            // 选中：accent 12% 淡底。不再画左侧竖条——它占掉内边距，首字会被压住
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, ga(30, th().accent));
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, control_fill(hover, press));
        }
        let icy = (r.top + r.bottom) as f32 * 0.5;
        glyph_queue(g, r.left as f32 + 16.0, icy, 13.0,
                    if active { g_accent() } else { g_dim() });
        text_center_y(hdc, "播放队列", (r.left + 36) as f32, icy,
                      if active { c_text() } else { c_dim() }, F_MD,
                      if active { W_SEMI } else { W_MED });
        let n = s.queue_display().len();
        if n > 0 {
            let num = format!("{}", n);
            let nw = text_w(hdc, &num, F_XS, W_REG);
            // 与「我喜欢」的计数同一套基线：行中线垂直居中，不再用 top+12
            text_center_y(hdc, &num, (r.right - 12 - nw) as f32, icy, c_faint(), F_XS, W_REG);
        }
    }

    fill_round(g, l.side_x + 16.0, l.queue_divider_y(), l.side_w - 32.0, 1.0, 0.5, hov(10));

    // folders: the caption row itself folds the list
    let hdr = l.folders_header();
    let hhot = s.hover_btn == 28 || s.pressed_btn == 28;
    if hhot {
        fill_round(g, hdr.left as f32, hdr.top as f32, (hdr.right - hdr.left) as f32,
                   (hdr.bottom - hdr.top) as f32, 7.0,
                   control_fill(hhot, s.pressed_btn == 28));
    }
    text_center_y(hdc, "文件夹", (l.side_x + 26.0) as f32,
                  (hdr.top + hdr.bottom) as f32 * 0.5,
                  c_dim(), F_XS, W_SEMI);

    // collapse arrow, right end of the header
    let tg = l.folders_toggle();
    let (tcx, tcy) = ((tg.left + tg.right) as f32 * 0.5, (tg.top + tg.bottom) as f32 * 0.5);
    let tcol = if s.hover_btn == 28 { g_text() } else { ga(255, th().faint) };
    {
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(tcol, 1.6, 2, &mut pen) == 0 && !pen.is_null() {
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
        text(hdc, "未添加", (l.side_x + 34.0) as i32, (l.side_y + 310.0) as i32,
             c_faint(), F_XS, W_REG);
    }
    let shown = if s.cfg.folders_open { l.folder_rows_capacity() } else { 0 };
    for (i, (dir, name, _)) in groups.iter().take(shown).enumerate() {
        let r = l.folder_nav_rect(i);
        let active = s.folder_filter.as_deref() == Some(dir.as_str());
        let hover = s.hover_nav_folder == Some(i);
        let press = s.pressed_folder == Some(i);
        if active {
            // 选中：accent 12% 淡底。不再画左侧竖条——它占掉内边距，首字会被压住
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, ga(30, th().accent));
        } else if hover || press {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, R_MD, control_fill(hover, press));
        }
        let fy = (r.top + r.bottom) as f32 * 0.5;
        // 纯文字：与导航同一左起点，省略号兜底
        let nm = ellipsize(hdc, name, F_XS, W_REG, (l.side_w - 58.0) as i32);
        text_center_y(hdc, &nm, (r.left + 18) as f32, fy,
                      if active { c_text() } else { c_dim() }, 11,
                      if active { 700 } else { 600 });
    }

    // settings lives at the very bottom, above the library stats
    let sr = l.settings_rect();
    let sactive = s.view == View::Settings;
    let shot = s.hover_nav == 8;
    let spress = s.pressed_nav == 8;
    if sactive {
        fill_round(g, sr.left as f32, sr.top as f32, (sr.right - sr.left) as f32,
                   (sr.bottom - sr.top) as f32, R_MD, ga(30, th().accent));
    } else if shot || spress {
        fill_round(g, sr.left as f32, sr.top as f32, (sr.right - sr.left) as f32,
                   (sr.bottom - sr.top) as f32, 10.0, control_fill(shot, spress));
    }
    let gcy = (sr.top + sr.bottom) as f32 * 0.5;
    glyph_sliders(g, sr.left as f32 + 16.0, gcy, 13.0,
                  if sactive { g_accent() } else { g_dim() });
    text_center_y(hdc, "设置", (sr.left + 36) as f32, gcy,
                  if sactive { c_text() } else { c_dim() }, F_MD,
                  if sactive { W_SEMI } else { W_MED });

    // library stats at the bottom of the panel（总时长属于调试信息，不再展示）
    let n = s.tracks.len();
    let stat = format!("{} 首  ·  {} 张专辑", n, s.albums.len());
    text(hdc, &stat, (l.side_x + 26.0) as i32,
         (l.side_y + l.side_h - 34.0) as i32, c_faint(), 11, 400);
}

/// 侧栏：六个导航项、播放队列、设置、文件夹折叠头、文件夹行。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) {
    for i in 0..6 {
        if rect_hit(&l.nav_rect(i), x, y) { h.nav = i as u8 + 1; }
    }
    if rect_hit(&l.queue_nav_rect(), x, y) { h.nav = 7; }
    if rect_hit(&l.settings_rect(), x, y) { h.nav = 8; }
    if rect_hit(&l.folders_header(), x, y) { h.btn = 28; }
    if s.cfg.folders_open {
        for i in 0..s.folder_groups().len().min(l.folder_rows_capacity()) {
            if rect_hit(&l.folder_nav_rect(i), x, y) { h.nav_folder = Some(i); }
        }
    }
}

