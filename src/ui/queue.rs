//! 播放队列：整页（设计稿风格：拖拽手柄 + 序号 + 封面 + 歌曲/歌手 + 专辑 + 时长 + 移除）
//! 和右下角小窗（小窗与整页共用行绘制）。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::gfx::{
    clip_begin, clip_end, draw_icon, fill_round, fill_round_grad, label, text,
    text_center_y, text_right_center_y,
};
use crate::state::State;
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, c_text2, g_accent, g_hover_bg, g_line, g_mute, g_text, g_text2,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::{scroll, widgets, Hit};

/// 小窗内的点击是否落在面板内（含阴影外扩）
pub(crate) fn inside(l: &Layout, x: f32, y: f32) -> bool {
    let r = l.queue_rect();
    x >= r.left as f32 - 20.0 && x <= r.right as f32 + 20.0
        && y >= r.top as f32 - 20.0 && y <= r.bottom as f32 + 20.0
}

/// 右下角队列小窗。
pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.queue_open { return; }
    let r = l.queue_rect();
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    crate::render::elevate::elevate(g, x, y, w, h, R_XL, crate::render::elevate::Level::Raised);
    fill_round(g, x, y, w, h, R_XL, crate::theme::g_panel());
    widgets::stroke_round(g, x, y, w, h, R_XL, crate::theme::g_line2());

    let list = s.queue_display();
    // 标题：设计稿 `.qp-head{padding:14px 16px;border-bottom:1px solid var(--line)}`
    label(hdc, "播放队列", x + 16.0, y + 27.0, 140.0, c_text(), F_MD, W_BOLD);
    let cnt = format!("{} 首", list.len());
    // 计数跟在标题实测宽度之后 + 8，不写死 x+92（标题一变长就压字）
    let tw = crate::render::gfx::text_w(hdc, "播放队列", F_MD, W_BOLD) as f32;
    text_center_y(hdc, &cnt, x + 16.0 + tw + 8.0, y + 27.0, c_mute(), F_XS, W_REG);
    // 头部底部分割线
    fill_round(g, x + 1.0, y + l.queue_header_h() - 1.5, w - 2.0, 1.0, 0.0, g_line());
    // 关闭键（26×26 r7）
    let cb = l.queue_close_btn();
    if s.hover_btn == ids::QUEUE_CLOSE {
        fill_round(g, cb.left as f32, cb.top as f32, (cb.right - cb.left) as f32,
                   (cb.bottom - cb.top) as f32, 7.0, g_hover_bg());
    }
    draw_icon(g, hdc, Icon::Close, (cb.left + cb.right) as f32 * 0.5,
              (cb.top + cb.bottom) as f32 * 0.5, 15.0,
              if s.hover_btn == ids::QUEUE_CLOSE { g_text() } else { g_mute() });

    // 列表
    let top = l.queue_list_top();
    let view_h = l.queue_list_h();
    let row_h = l.queue_row_h();
    let content = list.len() as f32 * row_h;
    let max = (content - view_h).max(0.0);
    let sc = s.queue_scroll.clamp(0.0, max).round();
    if list.is_empty() {
        text(hdc, "队列是空的", (x + 18.0) as i32, (top + 26.0) as i32, c_mute(), F_SM, W_REG);
        text(hdc, "在任意列表点「播放全部」生成队列", (x + 18.0) as i32,
             (top + 48.0) as i32, c_mute(), F_XS, W_REG);
        return;
    }
    let clip = clip_begin(g, hdc, x + 4.0, top, w - 8.0, view_h);
    let first = (sc / row_h).floor() as usize;
    let count = (view_h / row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= list.len() { break; }
        let ti = list[i];
        let Some(t) = s.tracks.get(ti) else { continue };
        let ry = top + i as f32 * row_h - sc;
        let cur = s.current == Some(ti);
        let picked = s.queue_selected == Some(i);
        let hot = s.queue_hover == Some(i);
        let held = s.queue_pressed == Some(i);
        // 设计稿 `.qp-list{padding:6px}` + `.qp-item{padding:0 10px}`
        widgets::row_bg(g, x + 6.0, ry, w - 12.0, row_h, hot, picked || cur, held);
        if cur { widgets::playing_bar(g, x + 6.0, ry + row_h * 0.5); }
        // 缩略图 36 r5、gap 10；标题 12/600、歌手 10/400、时长 10/400
        let thumb_x = x + 16.0;
        if let Some(c) = s.track_cover(ti) {
            let ring = crate::theme::g_panel_surface(hot, picked || cur, held);
            c.paint_on(g, thumb_x, ry + (row_h - 36.0) * 0.5, 36.0, 5.0, ring);
        } else {
            let (g1, g2) = crate::theme::cover_grad(ti);
            fill_round_grad(g, thumb_x, ry + (row_h - 36.0) * 0.5, 36.0, 36.0, 5.0, g1, g2);
        }
        let tx = thumb_x + 36.0 + 10.0;
        // 右侧留出时长 + 移除键的位置
        let tw = (w - 12.0 - (tx - x) - 56.0).max(60.0);
        label(hdc, &t.title, tx, ry + row_h * 0.5 - 7.0, tw,
              if cur { crate::theme::c_accent() } else { c_text() }, F_SM, W_SEMI);
        let artist = if t.artist.is_empty() { "未知艺术家" } else { t.artist.as_str() };
        label(hdc, artist, tx, ry + row_h * 0.5 + 9.0, tw, c_mute(), F_10, W_REG);
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        // 时长右对齐到移除键左侧（设计稿 `.qp-item .t` 在行尾）
        text_right_center_y(hdc, &dur, r.right as f32 - 34.0, ry + row_h * 0.5,
                            c_mute(), F_10, W_REG);
        if hot {
            draw_icon(g, hdc, Icon::Close, r.right as f32 - 22.0, ry + row_h * 0.5,
                      15.0, g_text());
        }
    }
    clip_end(g, hdc, clip);

    if max > 0.5 {
        crate::ui::scroll::bar(g, l, top, view_h, sc, max, content,
                               s.scroll_fade, s.scroll_hover);
    }
}

/// 队列整页。
pub(crate) unsafe fn draw_page(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let x = l.content_left();
    let w = l.content_w();
    let list = s.queue_display();
    let total_secs: u32 = list.iter().filter_map(|&ti| s.tracks.get(ti)).map(|t| t.duration).sum();
    let rest_secs: u32 = list.iter().skip(1)
        .filter_map(|&ti| s.tracks.get(ti)).map(|t| t.duration).sum();

    widgets::title_with_meta(hdc, x, l.queue_title_y(), "播放队列",
        &format!("{} 首 · 剩余 {} 分 {:02} 秒", list.len(), rest_secs / 60, rest_secs % 60),
        w);
    label(hdc, "当前待播列表，拖拽即可调整顺序。", x, l.queue_lead_y(), w * 0.6,
          c_mute(), F_SM, W_REG);
    widgets::subhead(hdc, x, l.queue_sub_y(), "待播放", w * 0.5);

    // 右侧工具胶囊：清空 / 保存为歌单（与 subhead 垂直居中）
    let cb = l.queue_page_clear_btn();
    widgets::tool_button(g, hdc, cb, "清空", Some(Icon::Close),
                         false, s.hover_btn == ids::QUEUE_CLEAR_PAGE);
    let sb = l.queue_page_save_btn();
    widgets::tool_button(g, hdc, sb, "保存为歌单", Some(Icon::Plus),
                         false, s.hover_btn == ids::QUEUE_SAVE);

    let table_top = l.queue_table_top();
    let list_top = table_top + crate::layout::THEAD_H;
    let view_h = (l.main_y + l.main_h - 12.0 - list_top).max(0.0);
    let row_h = crate::layout::queue_row_h();
    let content = list.len() as f32 * row_h;
    let max = (content - view_h).max(0.0);
    let sc = s.scroll_list.clamp(0.0, max).round();
    let _ = total_secs;

    if list.is_empty() {
        crate::ui::content::draw_empty_state(g, hdc, s, l, "队列是空的",
            "在任意列表点「播放全部」，就会生成待播队列", false);
        return;
    }

    // 表头：列几何统一来自 `layout::queue_cols`（绘制与命中同源）
    let qc = l.queue_cols();
    let cy = table_top + crate::layout::THEAD_H * 0.5;
    // 分割线（整行含 padding）
    let line_l = x;
    let line_r = l.content_right();
    fill_round(g, line_l, table_top + crate::layout::THEAD_H - 1.0,
               line_r - line_l, 1.0, 0.0, g_line());
    let hash_w = crate::render::gfx::text_w(hdc, "#", F_10, W_MED) as f32;
    text_center_y(hdc, "#", qc.num_cx - hash_w * 0.5, cy, c_mute(), F_10, W_MED);
    label(hdc, "歌曲", qc.info_x, cy, qc.info_w, c_mute(), F_10, W_MED);
    label(hdc, "专辑", qc.album_x, cy, qc.album_w, c_mute(), F_10, W_MED);
    crate::render::gfx::text_right_center_y(hdc, "时长", qc.dur_right, cy,
                                            c_mute(), F_10, W_MED);

    let clip = scroll::main_clip(g, hdc, l, list_top, view_h);
    let first = (sc / row_h).floor() as usize;
    let count = (view_h / row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= list.len() { break; }
        let ti = list[i];
        let Some(t) = s.tracks.get(ti) else { continue };
        let ry = list_top + i as f32 * row_h - sc;
        let cur = s.current == Some(ti);
        let hot = s.hover_row == Some(i);
        let held = s.pressed_row == Some(i);
        widgets::row_bg(g, x, ry, w, row_h, hot, cur, held);
        if cur { widgets::playing_bar(g, x, ry + row_h * 0.5); }
        let row_cy = ry + row_h * 0.5;
        // 拖拽手柄 + 序号（当前曲显示波形图标）
        draw_icon(g, hdc, Icon::Drag, qc.drag_cx, row_cy, 14.0, g_text2());
        if cur {
            draw_icon(g, hdc, Icon::Wave, qc.num_cx, row_cy, 12.0, g_accent());
        } else {
            text_center_y(hdc, &format!("{:02}", i + 1), qc.num_cx, row_cy,
                          c_mute(), F_XS, W_REG);
        }
        // 封面 38 r6
        if let Some(c) = s.track_cover(ti) {
            let ring = crate::theme::g_row_surface(hot, cur, held);
            c.paint_on(g, qc.thumb_x, ry + (row_h - 38.0) * 0.5, 38.0, R_SM, ring);
        } else {
            let (g1, g2) = crate::theme::cover_grad(ti);
            fill_round_grad(g, qc.thumb_x, ry + (row_h - 38.0) * 0.5, 38.0, 38.0, R_SM, g1, g2);
        }
        // 歌曲 / 歌手
        label(hdc, &t.title, qc.info_x, row_cy - 8.5, qc.info_w,
              if cur { crate::theme::c_accent() } else { c_text() }, F_SM, W_SEMI);
        let artist = if t.artist.is_empty() { "未知歌手" } else { t.artist.as_str() };
        label(hdc, artist, qc.info_x, row_cy + 9.5, qc.info_w, c_mute(), F_XS, W_REG);
        // 专辑
        if !t.album.is_empty() {
            label(hdc, &t.album, qc.album_x, row_cy, qc.album_w, c_text2(), F_XS, W_REG);
        }
        // 时长 + 移除
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right_center_y(hdc, &dur, qc.dur_right, row_cy, c_mute(), F_XS, W_REG);
        if hot {
            draw_icon(g, hdc, Icon::Close, qc.rm_cx, row_cy, 15.0, g_text());
        }
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, list_top, view_h, sc, max, content, s.scroll_fade, s.scroll_hover);
}

/// 小窗命中
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.queue_open || !inside(l, x, y) { return false; }
    if rect_hit(&l.queue_close_btn(), x, y) { h.btn = ids::QUEUE_CLOSE; return true; }
    let r = l.queue_rect();
    let top = l.queue_list_top();
    if y >= top && y < r.bottom as f32 && x >= r.left as f32 && x <= r.right as f32 {
        let list = s.queue_display();
        let max = s.queue_max_scroll(l);
        let sc = s.queue_scroll.clamp(0.0, max).round();
        let i = ((y - top + sc) / l.queue_row_h()).floor();
        if i >= 0.0 && (i as usize) < list.len() {
            if x >= r.right as f32 - 34.0 && x <= r.right as f32 - 8.0 {
                h.queue_remove = Some(i as usize);
            } else {
                h.queue_row = Some(i as usize);
            }
        }
    }
    true
}
