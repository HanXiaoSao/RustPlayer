//! 行右键菜单：绘制与命中的唯一出口。
//!
//! 固定四项、不做二级菜单：歌单加歌走「歌单详情页 → 添加歌曲」，
//! 不在这里再维护一层子菜单的悬停与收起。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{fill_round, text_center_y};
use crate::state::State;
use crate::theme::{control_fill, c_text, c_text2, ga, th};

const ITEMS: [&str; 4] = ["播放", "下一首播放", "收藏", "复制标题"];

/// 一次命中的结果：点在菜单项上 / 点在菜单空白处（吞掉，别透传） / 点在外面（收起）。
pub(crate) enum CtxHit {
    Item(usize),
    Inside,
    Outside,
}

pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let Some((ti, x, y)) = s.ctx else { return };
    let m = l.ctx_rect(x, y, ITEMS.len());
    let (mx, my) = (m.left as f32, m.top as f32);
    let (mw, mh) = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
    elevate(g, mx, my, mw, mh, 10.0, Level::Card);
    fill_round(g, mx, my, mw, mh, 10.0, ga(255, th().menu));
    let liked = s.tracks.get(ti).map(|t| s.liked.iter().any(|p| *p == t.path)).unwrap_or(false);
    for (i, label) in ITEMS.iter().enumerate() {
        let r = l.ctx_item(m, i);
        let hot = s.hover_ctx == Some(i);
        // 菜单项与其它文字胶囊同一档：静息无底、悬停 20
        if hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 8.0, control_fill(true, false));
        }
        let shown = if i == 2 {
            if liked { "取消收藏" } else { "收藏" }
        } else {
            label
        };
        text_center_y(hdc, shown, (r.left + 14) as f32, (r.top + r.bottom) as f32 * 0.5,
                      if hot { c_text() } else { c_text2() }, 11, 400);
    }
}

pub(crate) fn hit(s: &State, l: &Layout, x: f32, y: f32) -> Option<CtxHit> {
    let (_, mx, my) = s.ctx?;
    let m = l.ctx_rect(mx, my, ITEMS.len());
    if !rect_hit(&m, x, y) {
        return Some(CtxHit::Outside);
    }
    for i in 0..ITEMS.len() {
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
