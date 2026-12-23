//! 鼠标移动：拖拽（进度 / 队列 / 音量）优先，其次才是悬浮命中与按面板脏标记。
//!
//! 「按面板分别重绘」是这里最关键的一条：鼠标扫过底栏时不该顺带重画整张列表。
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use winapi::shared::windef::{HWND, POINT};
use winapi::um::winuser::{GetCursorPos, InvalidateRect, ScreenToClient};

use crate::app::now_ms;
use crate::audio::Audio;
use crate::layout::Layout;
use crate::lyrics::lyric_index;
use crate::render::client_size;
use crate::state::{State, View};
use crate::ui::hit_test;
use crate::{refresh_tip, VOL_LAST_MS};

pub(crate) fn on_move(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND) {
let (cw, chh) = client_size(ch);
let l = Layout::new(cw as f32, chh as f32);
let mut pt: POINT = unsafe { std::mem::zeroed() };
unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
let (x, y) = (pt.x as f32, pt.y as f32);
{
    // dragging the volume: paint every move, hit the mixer at 30 ms
    let mut s = state.borrow_mut();
    if s.prog_drag {
        let (px, _, pw, _) = l.progress();
        let p = if pw > 4.0 { ((x - px) / pw).clamp(0.0, 1.0) } else { 0.0 };
        s.prog_prev = Some(p);
        let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
        // 歌词跟着预览走，拖到哪句就显示哪句
        let ms = (p * total as f32) as u64 * 1000;
        let idx = lyric_index(&s.lrc, ms);
        s.lrc_idx = idx;
        unsafe { refresh_tip(ch, &s, &l); }
        drop(s);
        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
        return;
    }
    if s.queue_drag.is_some() {
        // 队列行拖拽：只更新落点，松手才真正重排
        let n = s.queue_display().len();
        let top = l.queue_list_top();
        let row_h = l.queue_row_h();
        let max = s.queue_max_scroll(&l);
        let scroll = s.queue_scroll.clamp(0.0, max);
        let t = (((y - top + scroll) / row_h).round() as i32)
            .clamp(0, n as i32) as usize;
        let changed = s.queue_drop != t;
        s.queue_drop = t;
        drop(s);
        if changed {
            unsafe { InvalidateRect(ch, &l.queue_rect(), 0); }
        }
        return;
    }
    if s.vol_drag {
        // 横向滑轨：左 = 0，右 = 1
        let (tx, _, tw, _) = l.volume(true);
        let v = if tw > 1.0 { ((x - tx) / tw).clamp(0.0, 1.0) } else { 0.0 };
        s.cfg.volume = v;
        if v > 0.001 { s.vol_before_mute = v; }
        s.tip_x = x; s.tip_y = y;
        unsafe { refresh_tip(ch, &s, &l); }
        drop(s);
        let now = now_ms();
        let due = unsafe { now.saturating_sub(VOL_LAST_MS) >= 30 };
        if due {
            unsafe { VOL_LAST_MS = now; }
            audio.shared.set_volume(v);
        }
        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
        return;
    }
}
let mut s = state.borrow_mut();
// 悬浮提示跟随指针：只存锚点，文案与位置由 ui::tip 派生
s.tip_x = x;
s.tip_y = y;
// 滚动条：贴着内容区右缘 14px，内容溢出时才算"在上面"
let over_scroll = x >= l.main_x + l.main_w - 16.0
    && x <= l.main_x + l.main_w
    && y >= l.view_top()
    && y <= l.main_y + l.main_h
    && crate::ui::content::scroll_max(&s, &l) > 0.5;
s.scroll_hover = over_scroll;
// 进度轨：上下各放 8px 命中带，悬浮时加粗并出现进度点
let (pgx, pgy, pgw, pgph) = l.progress();
let over_prog = !s.immersive && s.current.is_some()
    && x >= pgx && x <= pgx + pgw
    && y >= pgy - 8.0 && y <= pgy + pgph + 8.0;
s.hover_prog = over_prog;
let h = hit_test(&s, &l, x, y);
// 右键菜单开着时只跟踪菜单项，底下的行不再高亮
let ctx_hover = match crate::ui::ctx::hit(&s, &l, x, y) {
    Some(crate::ui::ctx::CtxHit::Item(i)) => Some(i),
    _ => None,
};
// 歌单总览的行 hover 存在 hover_pl（行号含义与歌曲行不同）
let pl_hover = if s.view == View::Playlists { h.row } else { None };
// 歌手 / 专辑网格卡片悬停
let card_hover = h.card_idx;
// 按面板分别判定：鼠标扫过底栏时不该顺带重绘整张列表与侧栏
// （以前任一 hover 变化就三块全脏，这是悬停时最大的一笔浪费）。
let overlay = s.queue_open || s.ctx.is_some() || s.close_ask;
let btn_changed = s.hover_btn != h.btn;
let title_dirty = btn_changed && s.view != View::Settings && !s.immersive;
let bar_dirty = s.hover_btn != h.btn || s.queue_hover != h.queue_row
    || s.hover_prog != over_prog;
let side_dirty = s.hover_nav != h.nav || s.hover_nav_folder != h.nav_folder
    || s.hover_side_pl != h.pl_item || s.hover_btn != h.btn;
let main_dirty = overlay
    || s.hover_row != h.row || s.hover_letter != h.letter
    || s.hover_pl != pl_hover
    || s.hover_card != card_hover
    || s.hover_folder != h.folder || s.hover_ctx != ctx_hover
    // 内容区按钮（Hero / 播放全部 / 详情页播放 / 队列页操作 / 歌单删除…）悬停
    || (matches!(s.view, View::Library | View::AllSongs | View::Artists | View::Albums
                          | View::Artist(_) | View::Album(_) | View::Queue
                          | View::Playlists | View::Playlist(_) | View::PlaylistAdd(_))
        && s.hover_btn != h.btn)
    // 设置页/歌单页的卡片高亮走 hover_btn，漏掉会让半透明底反复叠加成波纹
    || (s.view == View::Settings && s.hover_btn != h.btn);
s.queue_hover = h.queue_row;
s.hover_ctx = ctx_hover;
s.hover_nav = h.nav;
s.hover_btn = h.btn;
s.hover_row = h.row;
s.hover_pl = pl_hover;
s.hover_card = card_hover;
s.hover_side_pl = h.pl_item;
s.hover_folder = h.folder;
s.hover_nav_folder = h.nav_folder;
s.hover_letter = h.letter;
let immersive = s.immersive;
unsafe { refresh_tip(ch, &s, &l); }
drop(s);
unsafe {
    if immersive {
        if btn_changed { InvalidateRect(ch, std::ptr::null(), 0); }
    } else {
        if main_dirty { InvalidateRect(ch, &l.main_panel(), 0); }
        if side_dirty { InvalidateRect(ch, &l.side_panel(), 0); }
        if bar_dirty { InvalidateRect(ch, &l.bar_panel(), 0); }
        // 顶栏（返回 / 前进 / 主题 / 设置 / 窗口键 / 搜索框）的悬停态
        if title_dirty {
            InvalidateRect(ch, &l.title_panel(), 0);
        }
    }
}
}
