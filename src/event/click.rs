//! 鼠标左键抬起：一次点击的完整语义（拖拽收尾 → 控件 → 行 → 多选/双击）。
//!
//! 这是全项目分支最多的一处，单独成文件是为了让「点一下会发生什么」能在一屏内读完。
//! 函数返回即表示这次点击已经处理完：需要重绘的地方在内部直接 `InvalidateRect`。
use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use winapi::shared::windef::{HWND, POINT};
use winapi::um::winuser::{
    GetCursorPos, GetDoubleClickTime, GetFocus, GetKeyState, InvalidateRect, IsZoomed,
    PostMessageW, ReleaseCapture, ScreenToClient, SendMessageW, SetFocus, SetWindowPos,
    ShowWindow, HWND_TOP, SWP_NOACTIVATE, VK_CONTROL, VK_SHIFT, WM_CLOSE, WM_SETFONT,
};

use crate::app::{add_folder, now_ms, play_at, reload_library, rescan_library, step_track};
use crate::audio::Audio;
use crate::layout::{Layout, LYR_SLOT};
use crate::lyrics::lyric_index;
use crate::platform::set_dwm_border;
use crate::render::client_size;
use crate::render::gfx::font_for;
use crate::search_edit::{edit_set_text, edit_show, edit_text};
use crate::state::{SortKey, State, View};
use crate::theme::{is_dark, set_dark};
use crate::tray;
use crate::ui::content::{az_jump, locate_current};
use crate::ui::{hit_test, ids};
use crate::{queue_row_is_double, refresh_tip, EDIT_HWND, EDIT_SAVED, RENAME_ACTIVE, RENAME_DONE};

/// 左键抬起。`state` / `audio` 是共享句柄，`ch` 是画布、`wh` 是主窗口。
pub(crate) fn on_left_up(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND, wh: HWND) {
let (cw, chh) = client_size(ch);
let l = Layout::new(cw as f32, chh as f32);
let mut pt: POINT = unsafe { std::mem::zeroed() };
unsafe { GetCursorPos(&mut pt); ScreenToClient(ch, &mut pt); }
let (x, y) = (pt.x as f32, pt.y as f32);
{
    // 松手才 seek：拖动过程中不解码，避免每像素都重开一次 FLAC
    let dragging = { state.borrow().prog_drag };
    if dragging {
        let (total, p) = {
            let mut s = state.borrow_mut();
            s.prog_drag = false;
            let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
            // 保留 preview 值并给它一段保护期，避免 seek 落地前回弹
            s.prog_hold_until = crate::anim::now_ms() + 700;
            let p = s.prog_prev.unwrap_or(0.0);
            unsafe { refresh_tip(ch, &s, &l); }
            (total, p)
        };
        if total > 0 {
            audio.shared.seek((p * total as f32) as u64 * 1000);
        }
        unsafe {
            ReleaseCapture();
            InvalidateRect(ch, &l.bar_panel(), 0);
        }
        return;
    }
}
{
    let mut s = state.borrow_mut();
    if s.vol_drag {
        s.vol_drag = false;
        let (tx, _, tw, _) = l.volume(true);
        let v = if tw > 1.0 { ((x - tx) / tw).clamp(0.0, 1.0) } else { s.cfg.volume };
        s.cfg.volume = v;
        s.cfg.save();
        unsafe { refresh_tip(ch, &s, &l); }
        drop(s);
        audio.shared.set_volume(v);
        unsafe {
            ReleaseCapture();
            InvalidateRect(ch, &l.bar_panel(), 0);
        }
        return;
    }
}
{
    // 队列拖拽松手：重排 + 清状态；原地松手等于单击，继续走下面的选中/双击逻辑
    let mut s = state.borrow_mut();
    if let Some(from) = s.queue_drag {
        let to = s.queue_drop;
        let moved = to != from && to != from + 1;
        s.queue_drag = None;
        s.queue_pressed = None;
        if moved {
            s.move_queue(from, to);
        }
        drop(s);
        unsafe {
            ReleaseCapture();
            InvalidateRect(ch, &l.queue_rect(), 0);
        }
        if moved {
            return;
        }                    }
}
{
    let mut s = state.borrow_mut();
    if s.pressed_btn != 0 || s.pressed_row.is_some()
        || s.pressed_nav != 0 || s.pressed_folder.is_some()
        || s.queue_pressed.is_some() {
        s.pressed_btn = 0;
        s.pressed_row = None;
        s.pressed_nav = 0;
        s.pressed_folder = None;
        s.queue_pressed = None;
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
    }
}
let mut s = state.borrow_mut();
let h = hit_test(&s, &l, x, y);
let mut redraw_main = false;
let mut redraw_bar = false;
let mut redraw_side = false;
// 恢复态下第一次点播放：先记下要起播的位置，等 s 释放后再动音频
let mut resume_play: Option<(usize, u64)> = None;

// 右键菜单：命中在 hit_test 最前面，所以这里必须先于所有控件判断
if s.ctx.is_some() {
    let ti = s.ctx.map(|c| c.0);
    match h.btn {
        ids::CTX_PLAY => {
            s.ctx = None;
            s.hover_ctx = None;
            drop(s);
            if let Some(ti) = ti {
                play_at(state, audio, ti);
            }
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        ids::CTX_NEXT => {
            if let Some(ti) = ti { s.insert_next(ti); }
        }
        ids::CTX_COPY => {
            if let Some(ti) = ti {
                let t = s.tracks.get(ti).map(|t| t.title.clone()).unwrap_or_default();
                unsafe { crate::ui::ctx::copy_text(&t); }
            }
        }
        _ => {}
    }
    s.ctx = None;
    s.hover_ctx = None;
    s.pressed_ctx = None;
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}

if h.btn == ids::SEARCH_FIELD {
    // the field is a real control; give it the keyboard
    unsafe {
        let e = EDIT_HWND as HWND;
        if !e.is_null() {
            SetFocus(e);
        }
    }
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
// any click elsewhere takes the keyboard back from the field
unsafe {
    if EDIT_HWND != 0 && GetFocus() == EDIT_HWND as HWND {
        SetFocus(wh);
        InvalidateRect(ch, ptr::null(), 0);
    }
}

// 沉浸页：点进度条按比例跳，点歌词行跳到该句
if s.immersive && (h.btn == ids::IMM_PROGRESS || h.btn == ids::IMM_LYRIC) {
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    let ms = if h.btn == ids::IMM_LYRIC {
        h.row.and_then(|i| s.lrc.get(i)).map(|(t, _)| *t)
    } else {
        h.prog.filter(|_| total > 0)
            .map(|p| (p * total as f32) as u64 * 1000)
    };
    if let Some(ms) = ms {
        let idx = lyric_index(&s.lrc, ms);
        s.lrc_idx = idx;
        // 歌词列立即对齐到该句，而不是从上一次的位置慢慢滚过去
        s.lrc_y = -(idx.max(0) as f32) * LYR_SLOT;
        s.anim = false;
    }
    drop(s);
    if let Some(ms) = ms { audio.shared.seek(ms); }
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}

// 设置根页 → 子页面（17 扫描音乐 / 21 关闭窗口）
if h.btn == ids::SET_SCAN || h.btn == ids::SET_CLOSE {
    s.settings_page = match h.btn {
        ids::SET_SCAN => 1,
        _ => 4,
    };
    s.scroll_list = 0.0;
    s.scroll_list_t = 0.0;
    // 子页面也是一次页面过渡：淡入动画重新起算
    s.anim_page_at = crate::anim::now_ms();
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
// 子页面左上角返回：回到设置根列表
if h.btn == ids::SET_BACK {
    s.settings_page = 0;
    s.anim_page_at = crate::anim::now_ms();
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if h.btn == ids::THEME {
    let dark = !is_dark();
    set_dark(dark);
    unsafe { set_dwm_border(wh); }
    s.cfg.dark = dark;
    // 深浅主题的混色比例不同（0.13 vs 0.20），背景渐变要跟着重算
    s.cfg.save();
    // the EDIT paints with its own brush; nudge it or it keeps
    // the previous theme's fill
    unsafe {
        let e = EDIT_HWND as HWND;
        if !e.is_null() {
            InvalidateRect(e, ptr::null(), 1);
        }
    }
    // no mousemove follows a click, so clear it by hand: a lit
    // sun/moon button reads as "selected"
    s.hover_btn = 0;
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if h.btn == ids::IMM_CORNER || h.btn == ids::BAR_ART {
    // 9/14 标题栏与封面，37 底栏纯净按钮：都切沉浸歌词页
    s.immersive = if h.btn == ids::BAR_ART { true } else { !s.immersive };
    if s.immersive { s.queue_open = false; }
    if s.immersive {
        s.lrc_y = -(s.lrc_idx.max(0) as f32) * LYR_SLOT;
    }
    // no mousemove follows a click: drop the lit state by hand
    s.hover_btn = 0;
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if (ids::CLOSE_ASK..=ids::CLOSE_QUIT).contains(&h.btn) {
    // 设置页「关闭窗口时」：0 询问 / 1 最小化到托盘 / 2 直接退出
    let want = match h.btn {
        ids::CLOSE_ASK => 0, ids::CLOSE_TRAY => 1, _ => 2 };
    if s.cfg.close_action != want {
        s.cfg.close_action = want;
        s.cfg.save();
    }
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if (ids::CONFIRM_TRAY..=ids::CONFIRM_OUTSIDE).contains(&h.btn) {
    // 关闭确认框：最小化到托盘 / 退出 / 勾选"记住" / 点外部取消
    match h.btn {
        ids::CONFIRM_TRAY => {
            if s.close_remember { s.cfg.close_action = 1; s.cfg.save(); }
            s.close_ask = false;
            drop(s);
            unsafe { PostMessageW(wh, tray::WM_HIDE_TRAY, 0, 0); }
        }
        ids::CONFIRM_QUIT => {
            if s.close_remember { s.cfg.close_action = 2; s.cfg.save(); }
            s.close_ask = false;
            drop(s);
            unsafe {
                tray::allow_quit();
                PostMessageW(wh, WM_CLOSE, 0, 0);
            }
        }
        ids::CONFIRM_OUTSIDE => {
            // 点卡片外 = 取消：弹窗必须永远能关掉
            s.close_ask = false;
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
        }
        _ => {
            s.close_remember = !s.close_remember;
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
        }
    }
    return;
}
if h.btn == ids::SETTINGS_BTN {
    s.clear_search();
    s.set_view(View::Settings);
    s.scroll_list = 0.0; s.scroll_list_t = 0.0;
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if h.btn == ids::IMM_BACK {
    // 沉浸页左上向下箭头：退出沉浸，回到进入前的页面
    s.immersive = false;
    s.hover_btn = 0;
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
if (ids::WIN_MIN..=ids::WIN_CLOSE).contains(&h.btn) {
    let action = h.btn;
    let pref = s.cfg.close_action;
    // 关闭且还没记住选择 → 弹确认框
    if action == ids::WIN_CLOSE && pref == 0 {
        s.close_ask = true;
        s.close_remember = false;
        s.hover_btn = 0;
        drop(s);
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
        return;
    }
    // 最小化 = 隐藏到托盘（与主流播放器一致）；关闭按记住的选择走
    let hide = action == ids::WIN_MIN
        || (action == ids::WIN_CLOSE && pref == 1);
    s.hover_btn = 0;
    drop(s);
    unsafe {
        if action == ids::WIN_MAX {
            if IsZoomed(wh) != 0 { ShowWindow(wh, 9); }
            else { ShowWindow(wh, 3); }
            InvalidateRect(ch, ptr::null(), 0);
        } else if hide {
            PostMessageW(wh, tray::WM_HIDE_TRAY, 0, 0);
        } else {
            tray::allow_quit();
            PostMessageW(wh, WM_CLOSE, 0, 0);
        }
    }
    return;
}

if h.btn == ids::ADD_FOLDER {
    drop(s);
    add_folder(state, wh, ch);
    return;
}
if h.btn == ids::RESCAN {
    // 扫描中这个键就是"取消"，扫完才恢复成"重新扫描"
    let scanning = s.scan_running();
    drop(s);
    if scanning {
        state.borrow_mut().cancel_scan();
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
    } else {
        rescan_library(state, ch);
    }
    return;
}
if let Some(i) = h.folder {
    if i < s.cfg.folders.len() {
        s.cfg.folders.remove(i);
        s.cfg.save();
    }
    drop(s);
    reload_library(state, audio, ch);
    return;
}
if let Some(li) = h.letter {
    az_jump(&mut s, &l, li);
    redraw_main = true;
} else if h.btn == ids::FOLDERS_FOLD {
    s.cfg.folders_open = !s.cfg.folders_open;
    s.cfg.save();
    redraw_main = true;
    // the sidebar sits left of main_panel, so invalidating main
    // never repaints it - that is why folding seemed one-way
    redraw_side = true;
} else if let Some(fi) = h.nav_folder {
    let groups = s.folder_groups();
    if let Some((dir, _, _)) = groups.get(fi) {
        let dir = dir.clone();
        let next = if s.folder_filter.as_deref() == Some(dir.as_str()) {
            None // clicking the active folder clears the filter
        } else {
            Some(dir)
        };
        s.clear_search();
        s.set_folder_filter(next);
        s.set_view(View::Library);
    }
    redraw_main = true;
    redraw_side = true;
} else if (ids::SEL_NEXT..=ids::SEL_CANCEL).contains(&h.btn) {
    // 多选浮动条：下一首播放 / 加入队列 / 取消（收藏已移除）
    let tracks = s.sel_tracks();
    match h.btn {
        ids::SEL_NEXT => {
            // 倒序插入，最终顺序与列表一致（每一首都被插到 current 之后）
            for &t in tracks.iter().rev() { s.insert_next(t); }
        }
        ids::SEL_QUEUE => {
            for &t in &tracks {
                if !s.queue.contains(&t) { s.queue.push(t); }
            }
        }
        _ => {}
    }
    s.sel_clear();
    redraw_main = true; redraw_side = true; redraw_bar = true;
} else if h.btn == ids::PLAY_ALL {
    // play-all for the visible list, in the mode shown on screen
    let first = s.play_all();
    drop(s);
    if let Some(ti) = first {
        play_at(state, audio, ti);
    }
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
} else if h.btn == ids::LOCATE {
    locate_current(&mut s, &l);
    redraw_main = true;
} else if s.menu_open {
    match h.menu {
        Some(i) => s.set_sort(SortKey::all()[i]),
        None => s.menu_open = false,
    }
    redraw_main = true;
} else if h.btn == ids::SORT {
    s.menu_open = true;
    // 排序下拉弹出的动画起点
    s.anim_pop_at = crate::anim::now_ms();
    redraw_main = true;
} else if h.btn == ids::ALBUM_BACK {
    // 专辑页返回：回到进来时的那个列表（本地音乐/专辑/我喜欢…）
    let back = s.album_origin;
    s.set_view(back);
    redraw_main = true; redraw_side = true;
} else if h.nav == 6 {
    s.clear_search();
    s.set_view(View::Playlists);
    s.scroll_list = 0.0; s.scroll_list_t = 0.0;
    redraw_main = true; redraw_side = true;
} else if h.nav == 7 {
    // 侧栏「播放队列」= 独立整页。数据与右下角弹窗同源（queue_display），
    // 但界面保留；进页面时收起弹窗，避免两层队列叠在一起。
    // 队列与视图解耦后，这里清不清搜索词都不影响待播顺序
    s.queue_open = false;
    s.set_view(View::Queue);
    redraw_main = true; redraw_bar = true; redraw_side = true;
}
else if h.nav == 1 {
    // 侧栏第一项：全部歌曲，同时清掉文件夹筛选
    s.clear_search();
    s.set_folder_filter(None);
    s.set_view(View::AllSongs);
    redraw_main = true;
    redraw_side = true;
}
else if h.nav == 2 {
    s.clear_search(); s.set_view(View::Artists);
    redraw_main = true; redraw_side = true;
}
else if h.nav == 3 {
    s.clear_search(); s.set_view(View::Albums);
    redraw_main = true; redraw_side = true;
}
else if h.nav == 4 {
    // 收藏已移除：第 4 项变成「最近播放」
    s.clear_search(); s.set_view(View::Recent);
    redraw_main = true; redraw_side = true;
}
else if h.nav == 5 {
    s.clear_search(); s.set_view(View::Playlists);
    redraw_main = true; redraw_side = true;
}
else if (ids::PL_NEW..=ids::PL_BACK).contains(&h.btn) {
    // 歌单：40 新建 / 41 播放全部 / 42 添加歌曲 / 43 重命名
    //       44 删除歌单 / 45 完成添加 / 46 返回总览
    match h.btn {
        ids::PL_NEW => {
            let pi = s.new_playlist();
            s.set_view(View::Playlist(pi));
            s.scroll_list = 0.0;
            s.scroll_list_t = 0.0;
        }
        ids::PL_PLAY_ALL => {
            let first = s.play_all();
            drop(s);
            if let Some(ti) = first {
                play_at(state, audio, ti);
            }
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        ids::PL_ADD => {
            if let View::Playlist(pi) = s.view {
                s.set_view(View::PlaylistAdd(pi));
                s.scroll_list = 0.0;
                s.scroll_list_t = 0.0;
            }
        }
        ids::PL_RENAME => {
            if let View::Playlist(pi) = s.view {
                let name = s.playlist_name(pi).to_string();
                s.renaming = Some(pi);
                unsafe {
                    let saved = edit_text();
                    *EDIT_SAVED.lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(saved);
                    let e = EDIT_HWND as HWND;
                    if !e.is_null() {
                        // 借用真的 EDIT：输入法 / 选区 / 粘贴全都现成
                        let b = l.pl_title_box();
                        SendMessageW(e, WM_SETFONT, font_for(18, 700), 1);
                        SetWindowPos(e, HWND_TOP, b.left + 14, b.top + 5,
                                     (b.right - b.left) - 28, 26, SWP_NOACTIVATE);
                        edit_set_text(&name);
                        edit_show(true);
                        SetFocus(e);
                        SendMessageW(e, 0x00B1, 0, -1); // EM_SETSEL：全选
                        RENAME_DONE.store(0, Ordering::Relaxed);
                        RENAME_ACTIVE.store(true, Ordering::Relaxed);
                    }
                }
            }
        }
        ids::PL_DELETE => {
            if let Some(pi) = s.hover_pl {
                s.delete_playlist(pi);
            }
        }
        ids::PL_DONE => {
            if let View::PlaylistAdd(pi) = s.view {
                s.set_view(View::Playlist(pi));
            }
        }
        ids::PL_BACK => {
            if matches!(s.view, View::Playlist(_) | View::PlaylistAdd(_)) {
                s.set_view(View::Playlists);
                s.scroll_list = 0.0;
                s.scroll_list_t = 0.0;
            }
        }
        _ => {}
    }
    redraw_main = true;
    redraw_side = true;
}
else if h.btn == ids::PLAY {
    // 恢复态下第一次点播放：按恢复位置起播，而不是干翻转
    let idle = !audio.shared.playing.load(Ordering::Relaxed);
    match (idle, s.current) {
        (true, Some(ti)) if s.resume_ms > 0 => resume_play = Some((ti, s.resume_ms)),
        _ => {
            audio.shared.playing.store(idle, Ordering::Relaxed);
            redraw_bar = true;
        }
    }
} else if h.btn == ids::PREV || h.btn == ids::NEXT {
    let target = step_track(&mut s, h.btn == ids::NEXT);
    if let Some(t) = target {
        drop(s);
        play_at(state, audio, t);
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
        return;
    }
} else if h.btn == ids::ALBUM_PLAY_ALL {
    if let View::Album(ai) = s.view {
        if let Some(&ti) = s.albums.get(ai).and_then(|a| a.tracks.first()) {
            drop(s);
            play_at(state, audio, ti);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
    }
} else if h.btn == ids::QUEUE_POPUP {
    // 右下角列表按钮：打开 / 关闭播放队列弹窗
    s.queue_open = !s.queue_open;
    if s.queue_open {
        // 队列弹窗弹出的动画起点
        s.anim_pop_at = crate::anim::now_ms();
    }
    s.queue_scroll = 0.0;
    s.queue_scroll_t = 0.0;
    redraw_main = true; redraw_bar = true;
} else if h.btn == ids::QUEUE_CLEAR_POPUP || h.btn == ids::QUEUE_CLEAR_PAGE {
    // 清空队列：弹窗与独立页同一个动作
    s.queue_clear();
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
} else if let Some(qi) = h.queue_remove {
    // 行尾移除：正在播的那首不受影响，只是不再属于待播序列
    s.queue_remove(qi);
    drop(s);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
} else if h.btn == ids::QUEUE_DISMISS || h.btn == ids::QUEUE_CLOSE {
    // 点弹窗外或点关闭：只收起弹窗
    s.queue_open = false;
    redraw_main = true; redraw_bar = true;
} else if h.btn == ids::PLAY_MODE {
    // 模式**单键**轮换三态：列表循环 → 单曲循环 → 随机 → 列表循环。
    // 旧版把随机与循环拆成两颗独立开关，挤在一起看不清，已合并。
    let next = s.play_mode.next();
    s.set_play_mode(next);
    s.cfg.play_mode = s.play_mode.as_str().to_string();
    s.cfg.save();
    s.queue_scroll = 0.0;
    s.queue_scroll_t = 0.0;
    redraw_main = true; redraw_bar = true; redraw_side = true;
} else if h.btn == ids::VOL_BTN {
    // 喇叭键：静音 / 恢复，滑轨本身常驻可拖
    let v = if s.cfg.volume > 0.001 {
        s.vol_before_mute = s.cfg.volume;
        0.0
    } else {
        if s.vol_before_mute <= 0.001 { s.vol_before_mute = 0.5; }
        s.vol_before_mute
    };
    s.cfg.volume = v;
    s.cfg.save();
    drop(s);
    audio.shared.set_volume(v);
    unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
    return;
} else if let Some(qi) = h.queue_row {
    // 单击只选中高亮，双击才播放（和主列表一致）
    if queue_row_is_double(qi) {
        let list = s.queue_display();
        if let Some(&ti) = list.get(qi) {
            s.sync_shuffle_pos(ti);
            drop(s);
            play_at(state, audio, ti);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
    } else {
        s.queue_selected = Some(qi);
        redraw_main = true;
    }
} else {
    if let Some(hi) = h.heart {
        // 歌单详情：行尾叉 = 移出；添加页：行尾 ＋/✓ = 加入 / 移出
        if let View::Playlist(pi) = s.view {
            if let Some(ti) = s.track_at_row(hi) {
                s.remove_from_playlist(pi, ti);
            }
            redraw_main = true;
        } else if let View::PlaylistAdd(pi) = s.view {
            if let Some(ti) = s.track_at_row(hi) {
                s.toggle_playlist(pi, ti);
            }
            redraw_main = true;
        }
    } else if let Some(ri) = h.row {
        // 歌单总览：点行进详情
        if s.view == View::Playlists {
            s.set_view(View::Playlist(ri));
            s.scroll_list = 0.0;
            s.scroll_list_t = 0.0;
            redraw_main = true;
            redraw_side = true;
        } else if let View::PlaylistAdd(pi) = s.view {
            // 添加页：整行单击也能加 / 移出，不必非去点那个小图标
            if let Some(ti) = s.track_at_row(ri) {
                s.toggle_playlist(pi, ti);
            }
            redraw_main = true;
        } else if s.view == View::Albums {
            // 专辑总览：行号就是 album_order 的下标，点行进专辑页
            if let Some(&ai) = s.album_order.get(ri) {
                s.album_origin = s.view;
                s.set_view(View::Album(ai));
            }
            redraw_main = true;
            redraw_side = true;
        } else {
        let target = if s.view == View::Queue {
            s.queue_display().get(ri).copied()
        } else if s.search_query.is_empty() {
            s.track_at_row(ri)
        } else {
            s.search_results().get(ri).copied()
        };
        if let Some(ti) = target {
            // Ctrl / Shift = 多选：只改选区，不改当前播放、不触发双击播放
            let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT) } < 0;
            if ctrl || shift {
                if ctrl { s.sel_toggle(ti); } else { s.sel_range_to(ti); }
                s.last_click = None;
                drop(s);
                unsafe { InvalidateRect(ch, &l.main_panel(), 0); }
                return;
            }
            s.sel_clear();
            let now = now_ms();
            let window = unsafe { GetDoubleClickTime() } as u64;
            let dbl = s.last_click
                .is_some_and(|(t, ms)| t == ti
                    && now.saturating_sub(ms) <= window);
            s.selected = Some(ti);
            if dbl {
                s.last_click = None;
                drop(s);
                play_at(state, audio, ti);
                unsafe { InvalidateRect(ch, ptr::null(), 0); }
                return;
            }
            s.last_click = Some((ti, now));
            redraw_main = true;
        }
        }
    }
}
drop(s);
if let Some((ti, ms)) = resume_play {
    play_at(state, audio, ti);
    audio.shared.seek(ms);
    unsafe { InvalidateRect(ch, ptr::null(), 0); }
    return;
}
unsafe {
    if redraw_main { InvalidateRect(ch, &l.main_panel(), 0); }
    if redraw_bar { InvalidateRect(ch, &l.bar_panel(), 0); }
    if redraw_side { InvalidateRect(ch, &l.side_panel(), 0); }
}
}
