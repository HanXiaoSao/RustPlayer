//! 右下角播放队列弹窗：显示真实待播顺序，单击选中、双击播放，滚动选曲。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{clip_begin, clip_end, ellipsize, fill_round, text, text_center_y, text_right};
use crate::layout::{Layout, rect_hit};
use crate::state::State;
use crate::ui::list::row_backdrop;
use crate::theme::{c_accent, c_faint, c_mute, c_text, c_text2, control_fill, g_accent, ga, hov, is_dark, th};
use crate::ui::Hit;

/// 点击是否落在弹窗内（含阴影外扩的一圈）
pub(crate) fn inside(l: &Layout, x: f32, y: f32) -> bool {
    let r = l.queue_rect();
    x >= r.left as f32 - 20.0 && x <= r.right as f32 + 20.0
        && y >= r.top as f32 - 20.0 && y <= r.bottom as f32 + 20.0
}

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    if !s.queue_open {
        return;
    }
    let r = l.queue_rect();
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    elevate(g, x, y, w, h, 14.0, Level::Raised);
    fill_round(g, x, y, w, h, 14.0, ga(255, th().menu));
    // 顶部一条极淡的高光，让面板不那么"平"
    fill_round(g, x + 1.0, y + 1.0, w - 2.0, 1.0, 0.5, hov(if is_dark() { 16 } else { 0 }));

    let list = s.queue_display();

    // 标题直接左对齐（原来左上角的模式图标与队列无关，已移除）
    text_center_y(hdc, "播放队列", (x + 18.0) as f32, y + 23.0, c_text(), 13, 700);
    let cnt = format!("{} 首", list.len());
    text_center_y(hdc, &cnt, x + 92.0, y + 23.0, c_mute(), 10, 400);

    // 清空：与独立页同一动作（id 64）
    let clb = l.queue_clear_btn();
    let clhot = s.hover_btn == 64;
    let clfill = control_fill(clhot, s.pressed_btn == 64);
    if clfill != 0 {
        fill_round(g, clb.left as f32, clb.top as f32, (clb.right - clb.left) as f32,
                   (clb.bottom - clb.top) as f32, 6.0, clfill);
    }
    text_center_y(hdc, "清空", (clb.left + clb.right) as f32 * 0.5, (clb.top + clb.bottom) as f32 * 0.5,
                  if clhot { c_text() } else { c_mute() }, 10, 400);

    // 关闭
    let cb = l.queue_close_btn();
    let cfill = control_fill(s.hover_btn == 33, s.pressed_btn == 33);
    if cfill != 0 {
        fill_round(g, cb.left as f32, cb.top as f32, (cb.right - cb.left) as f32,
                   (cb.bottom - cb.top) as f32, 8.0, cfill);
    }
    let ccx = (cb.left + cb.right) as f32 * 0.5;
    let ccy = (cb.top + cb.bottom) as f32 * 0.5;
    let col = if s.hover_btn == 33 { c_text() } else { c_mute() };
    text_center_y(hdc, "×", ccx, ccy, col, 15, 400);

    // 标题栏下方不再画横线：参考图是干净的连续面板

    let top = l.queue_list_top();
    let view_h = l.queue_list_h();
    let row_h = l.queue_row_h();
    let content = list.len() as f32 * row_h;
    let max = (content - view_h).max(0.0);
    let scroll = s.queue_scroll.clamp(0.0, max).round();
    if list.is_empty() {
        text(hdc, "队列是空的", (x + 18.0) as i32, (top + 22.0) as i32, c_faint(), 11, 400);
        text(hdc, "在任意列表点「播放全部」生成队列", (x + 18.0) as i32,
             (top + 44.0) as i32, c_faint(), 10, 400);
        return;
    }

    // 列表区必须**同时**裁 GDI 与 GDI+：只裁 DC 时高亮块/序号徽章照旧画到标题栏上，
    // 只裁 GDI+ 时文字又会漏出去。高度为 0 时直接不画行。
    let clip = clip_begin(g, hdc, x + 4.0, top, w - 8.0, view_h);
    let first = (scroll / row_h).floor() as usize;
    let count = (view_h / row_h) as usize + 2;
    for k in 0..count {
        let i = first + k;
        if i >= list.len() { break; }
        let ti = list[i];
        let Some(t) = s.tracks.get(ti) else { continue };
        let ry = top + i as f32 * row_h - scroll;
        let cur = s.current == Some(ti);
        let picked = s.queue_selected == Some(i);
        let hot = s.queue_hover == Some(i);
        let held = s.queue_pressed == Some(i);
        let edge = x + 10.0;
        let rw = w - 20.0;
        // 与歌曲表共用同一套四级权重（row_backdrop），不再手写第二份
        row_backdrop(g, edge, ry, rw, row_h, cur, held, picked, hot);

        // 序号徽章 / 正在播放指示
        let bx = edge + 10.0;
        let by = ry + row_h * 0.5;
        if cur {
            fill_round(g, bx - 9.0, by - 9.0, 18.0, 18.0, 9.0, g_accent());
            // 三根小竖条 = 正在播放
            for d in [-4.0, 0.0, 4.0] {
                fill_round(g, bx + d - 1.0, by - 4.0, 2.0, 8.0, 1.0,
                           ga(255, th().on_accent));
            }
        } else {
            fill_round(g, bx - 9.0, by - 9.0, 18.0, 18.0, 9.0, hov(16));
            text(hdc, &format!("{}", i + 1), (bx - 6.0) as i32, (by - 7.0) as i32,
                 c_faint(), 10, 400);
        }

        let tx = bx + 16.0;
        let tw = (rw - 74.0) as i32;
        let title = ellipsize(hdc, &t.title, 11, if cur { 600 } else { 400 }, tw);
        text(hdc, &title, tx as i32, (by - 12.0) as i32,
             if cur { c_accent() } else { c_text2() }, 11, if cur { 600 } else { 400 });
        let artist = if t.artist.is_empty() { "未知艺术家" } else { t.artist.as_str() };
        let artist = ellipsize(hdc, artist, 9, 400, tw);
        text(hdc, &artist, tx as i32, (by + 3.0) as i32, c_mute(), 9, 400);
        let dur = format!("{}:{:02}", t.duration / 60, t.duration % 60);
        text_right(hdc, &dur, (r.right - 44) as i32, (by - 6.0) as i32,
                   c_mute(), 9, 400);
        // 行尾移除键：只在悬停 / 选中 / 正在播的行出现，避免整列都是叉
        if hot || picked || cur {
            text_center_y(hdc, "×", r.right as f32 - 30.0, by,
                          if hot { c_text() } else { c_mute() }, 13, 400);
        }
    }
    // 拖拽重排：被拖的行淡下去，落点画一条 2px 强调线
    if let Some(from) = s.queue_drag {
        if from < list.len() {
            let ry = top + from as f32 * row_h - scroll;
            if ry + row_h > top && ry < top + view_h {
                fill_round(g, x + 10.0, ry + 2.0, w - 20.0, row_h - 4.0, 9.0,
                           hov(if is_dark() { 18 } else { 12 }));
            }
        }
        let ty = (top + s.queue_drop as f32 * row_h - scroll).clamp(top, top + view_h);
        fill_round(g, x + 10.0, ty - 1.0, w - 20.0, 2.0, 1.0, g_accent());
    }
    clip_end(g, hdc, clip);

    if max > 0.5 {
        let sx = r.right as f32 - 5.0;
        fill_round(g, sx, top + 4.0, 3.0, view_h - 8.0, 1.5, hov(12));
        let ratio = (view_h / content).clamp(0.06, 1.0);
        let thumb = (view_h * ratio).max(24.0);
        let sy = top + 4.0 + (view_h - 8.0 - thumb).max(1.0) * (scroll / max).clamp(0.0, 1.0);
        fill_round(g, sx, sy, 3.0, thumb, 1.5, hov(if is_dark() { 90 } else { 80 }));
    }
}

/// 面板内命中：关闭 / 行。返回 true 表示面板吞掉这次点击。
pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if !s.queue_open || !inside(l, x, y) {
        return false;
    }
    if rect_hit(&l.queue_close_btn(), x, y) {
        h.btn = 33;
        return true;
    }
    if rect_hit(&l.queue_clear_btn(), x, y) {
        h.btn = 64;
        return true;
    }
    let r = l.queue_rect();
    let top = l.queue_list_top();
    if y >= top && y < r.bottom as f32 && x >= r.left as f32 && x <= r.right as f32 {
        let list = s.queue_display();
        let max = s.queue_max_scroll(l);
        let scroll = s.queue_scroll.clamp(0.0, max).round();
        let i = ((y - top + scroll) / l.queue_row_h()).floor();
        if i >= 0.0 && (i as usize) < list.len() {
            // 行尾那一小条是「移除」，其余部分仍是选中/播放
            if x >= r.right as f32 - 44.0 && x <= r.right as f32 - 16.0 {
                h.queue_remove = Some(i as usize);
            } else {
                h.queue_row = Some(i as usize);
            }
        }
    }
    true
}
