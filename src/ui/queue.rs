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
use crate::theme::{c_mute, c_text, c_text2, g_hover_bg, g_menu, g_mute, g_text};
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
    fill_round(g, x, y, w, h, R_XL, g_menu());
    widgets::stroke_round(g, x, y, w, h, R_XL, crate::theme::g_line2());

    let list = s.queue_display();
    // 标题
    label(hdc, "播放队列", x + 18.0, y + 26.0, 140.0, c_text(), F_MD, W_BOLD);
    let cnt = format!("{} 首", list.len());
    let cw = crate::render::gfx::text_w(hdc, &cnt, F_XS, W_REG) as f32;
    text_center_y(hdc, &cnt, x + 92.0, y + 27.0, c_mute(), F_XS, W_REG);
    let _ = cw;
    // 清空 + 关闭
    let clb = l.queue_clear_btn();
    if s.hover_btn == ids::QUEUE_CLEAR_POPUP {
        fill_round(g, clb.left as f32, clb.top as f32, (clb.right - clb.left) as f32,
                   (clb.bottom - clb.top) as f32, R_SM, g_hover_bg());
    }
    text_center_y(hdc, "清空", (clb.left + clb.right) as f32 * 0.5,
                  (clb.top + clb.bottom) as f32 * 0.5, c_mute(), F_XS, W_REG);
    let cb = l.queue_close_btn();
    if s.hover_btn == ids::QUEUE_CLOSE {
        fill_round(g, cb.left as f32, cb.top as f32, (cb.right - cb.left) as f32,
                   (cb.bottom - cb.top) as f32, R_MD, g_hover_bg());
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
        widgets::row_bg(g, x + 6.0, ry, w - 12.0, row_h, hot, picked, held);
        if cur { widgets::playing_bar(g, x + 8.0, ry + row_h * 0.5); }
        let thumb_x = x + 16.0;
        let (g1, g2) = crate::theme::cover_grad(i);
        fill_round_grad(g, thumb_x, ry + (row_h - 36.0) * 0.5, 36.0, 36.0, R_SM, g1, g2);
        let tx = thumb_x + 46.0;
        let tw = (w - 100.0).max(60.0);
        label(hdc, &t.title, tx, ry + row_h * 0.5 - 9.0, tw,
              if cur { c_text() } else { c_text2() }, F_SM,
              if cur { W_SEMI } else { W_MED });
        let artist = if t.artist.is_empty() { "未知艺术家" } else { t.artist.as_str() };
        label(hdc, artist, tx, ry + row_h * 0.5 + 9.0, tw, c_mute(), F_10, W_REG);
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right_center_y(hdc, &dur, r.right as f32 - 34.0, ry + row_h * 0.5,
                            c_mute(), F_10, W_REG);
        if hot || picked || cur {
            draw_icon(g, hdc, Icon::Close, r.right as f32 - 20.0, ry + row_h * 0.5,
                      13.0, if hot { g_text() } else { g_mute() });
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
    let top = l.view_top();
    let w = l.content_w();
    let list = s.queue_display();
    let total_secs: u32 = list.iter().filter_map(|&ti| s.tracks.get(ti)).map(|t| t.duration).sum();

    label(hdc, "播放队列", x, top + 34.0, 200.0, c_text(), F_4XL, W_BOLD);
    label(hdc, &format!("{} 首 · 剩余 {}", list.len(),
                        crate::ui::widgets::fmt_duration(total_secs)),
          x + 110.0, top + 36.0, 300.0, c_mute(), F_LG, W_REG);

    // 清空 / 保存为歌单
    let cb = l.queue_page_clear_btn();
    widgets::button(g, hdc, cb, widgets::ButtonKind::Secondary, "清空", None,
                    s.hover_btn == ids::QUEUE_CLEAR_PAGE, s.pressed_btn == ids::QUEUE_CLEAR_PAGE);
    let sb = l.queue_save_btn();
    widgets::button(g, hdc, sb, widgets::ButtonKind::Primary, "保存为歌单",
                    Some(Icon::Plus), s.hover_btn == ids::QUEUE_SAVE,
                    s.pressed_btn == ids::QUEUE_SAVE);

    let table_top = l.table_top(crate::state::View::Queue);
    let list_top = table_top + 34.0;
    let view_h = (l.main_y + l.main_h - 12.0 - list_top).max(0.0);
    let row_h = crate::layout::QUEUE_ROW_H;
    let content = list.len() as f32 * row_h;
    let max = (content - view_h).max(0.0);
    let sc = s.scroll_list.clamp(0.0, max).round();

    if list.is_empty() {
        crate::ui::content::draw_empty_state(g, hdc, s, l, "队列是空的",
            "在任意列表点「播放全部」，就会生成待播队列", false);
        return;
    }

    // 表头
    let cy = table_top + 17.0;
    let hash_w = crate::render::gfx::text_w(hdc, "#", F_10, W_MED) as f32;
    text_center_y(hdc, "#", x + 40.0 - hash_w * 0.5, cy, c_mute(), F_10, W_MED);
    label(hdc, "歌曲", x + 112.0, cy, 200.0, c_mute(), F_10, W_MED);
    label(hdc, "专辑", x + w * 0.62, cy, w * 0.25, c_mute(), F_10, W_MED);
    crate::render::gfx::text_right_center_y(hdc, "时长", l.content_right() - 26.0, cy,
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
        widgets::row_bg(g, x, ry, w, row_h, hot, false, held);
        if cur { widgets::playing_bar(g, x, ry + row_h * 0.5); }
        // 拖拽手柄 + 序号
        draw_icon(g, hdc, Icon::Drag, x + 14.0, ry + row_h * 0.5, 14.0, g_mute());
        text_center_y(hdc, &format!("{}", i + 1), x + 40.0, ry + row_h * 0.5,
                      if cur { c_text() } else { c_mute() }, F_XS, W_REG);
        // 封面
        let (g1, g2) = crate::theme::cover_grad(i);
        fill_round_grad(g, x + 62.0, ry + (row_h - 38.0) * 0.5, 38.0, 38.0, R_SM, g1, g2);
        // 歌曲 / 歌手
        let tx = x + 112.0;
        let tw = (w * 0.45).max(120.0);
        label(hdc, &t.title, tx, ry + row_h * 0.5 - 10.0, tw, c_text(), F_SM, W_SEMI);
        let artist = if t.artist.is_empty() { "未知歌手" } else { t.artist.as_str() };
        label(hdc, artist, tx, ry + row_h * 0.5 + 10.0, tw, c_mute(), F_10, W_REG);
        // 专辑
        if !t.album.is_empty() {
            label(hdc, &t.album, x + w * 0.62, ry + row_h * 0.5, w * 0.25, c_text2(), F_XS, W_REG);
        }
        // 时长 + 移除
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right_center_y(hdc, &dur, l.content_right() - 26.0, ry + row_h * 0.5,
                            c_mute(), F_10, W_REG);
        if hot || cur {
            draw_icon(g, hdc, Icon::Close, l.content_right() - 8.0, ry + row_h * 0.5,
                      13.0, if hot { g_text() } else { g_mute() });
        }
    }
    clip_end(g, hdc, clip);
    scroll::bar(g, l, list_top, view_h, sc, max, content, s.scroll_fade, s.scroll_hover);
}

/// 小窗命中
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.queue_open || !inside(l, x, y) { return false; }
    if rect_hit(&l.queue_close_btn(), x, y) { h.btn = ids::QUEUE_CLOSE; return true; }
    if rect_hit(&l.queue_clear_btn(), x, y) { h.btn = ids::QUEUE_CLEAR_POPUP; return true; }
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
