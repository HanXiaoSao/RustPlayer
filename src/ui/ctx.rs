//! 右键弹层：绘制与命中的唯一出口。
//!
//! 两种用途共用同一套位置、悬停与收起逻辑，由 `State::ctx_kind` 选择条目：
//! - `CtxKind::Track`：歌曲行右键（播放 / 下一首播放 / 复制标题）
//! - `CtxKind::AddToPlaylist`：详情页「加入歌单」，条目是歌单名
//!
//! 不新建第二套弹层——两套弹层意味着两套收起条件，历史上就是这里出过
//! "菜单关不掉、整窗点不动" 的事故。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{fill_round, text_center_y};
use crate::state::{CtxKind, State};
use crate::theme::{control_fill, c_text, c_text2, ga, th};

const TRACK_ITEMS: [&str; 3] = ["播放", "下一首播放", "复制标题"];

/// 当前菜单的条目。`AddToPlaylist` 的条目来自配置里的歌单名。
pub(crate) fn items(s: &State) -> Vec<String> {
    match s.ctx_kind {
        CtxKind::Track => TRACK_ITEMS.iter().map(|x| x.to_string()).collect(),
        CtxKind::AddToPlaylist => {
            let mut v: Vec<String> = s.cfg.playlists.iter().map(|p| p.name.clone()).collect();
            if v.is_empty() { v.push("还没有歌单".to_string()); }
            v
        }
    }
}

/// 一次命中的结果：点在菜单项上 / 点在菜单空白处（吞掉，别透传） / 点在外面（收起）。
pub(crate) enum CtxHit {
    Item(usize),
    Inside,
    Outside,
}

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let Some((_, x, y)) = s.ctx else { return };
    let list = items(s);
    let m = l.ctx_rect(x, y, list.len());
    let (mx, my) = (m.left as f32, m.top as f32);
    let (mw, mh) = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
    elevate(g, mx, my, mw, mh, 10.0, Level::Card);
    fill_round(g, mx, my, mw, mh, 10.0, ga(255, th().panel));
    for (i, label) in list.iter().enumerate() {
        let r = l.ctx_item(m, i);
        let hot = s.hover_ctx == Some(i);
        // 菜单项与其它文字胶囊同一档：静息无底、悬停 20
        if hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 8.0, control_fill(true, false));
        }
        text_center_y(hdc, label, (r.left + 14) as f32, (r.top + r.bottom) as f32 * 0.5,
                      if hot { c_text() } else { c_text2() }, 11, 400);
    }
}

pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32) -> Option<CtxHit> {
    let (_, mx, my) = s.ctx?;
    let n = items(s).len();
    let m = l.ctx_rect(mx, my, n);
    if !rect_hit(&m, x, y) {
        return Some(CtxHit::Outside);
    }
    for i in 0..n {
        if rect_hit(&l.ctx_item(m, i), x, y) {
            return Some(CtxHit::Item(i));
        }
    }
    Some(CtxHit::Inside)
}

/// 复制到剪贴板（CF_UNICODETEXT）。复制不是关键路径，失败就静默。
pub(crate) unsafe fn copy_text(s: &str) {
    use winapi::um::winbase::{GlobalAlloc, GlobalFree, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use winapi::um::winuser::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData, CF_UNICODETEXT,
    };
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    if OpenClipboard(std::ptr::null_mut()) == 0 {
        return;
    }
    EmptyClipboard();
    let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
    if h.is_null() {
        CloseClipboard();
        return;
    }
    let p = GlobalLock(h) as *mut u16;
    if p.is_null() {
        GlobalFree(h);
        CloseClipboard();
        return;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
    GlobalUnlock(h);
    // 交给系统后句柄归剪贴板所有，不能再 free
    if SetClipboardData(CF_UNICODETEXT, h as *mut c_void).is_null() {
        GlobalFree(h);
    }
    CloseClipboard();
}
