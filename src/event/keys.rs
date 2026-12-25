//! 键盘：空格播放/暂停、方向键切歌与音量、Ctrl+A 全选、Ctrl+F 搜索、Esc 逐层退出。
//!
//! `key` 是虚拟键码（`EventData::on_key` 的结果）；Esc 的优先级顺序在这里定义，
//! 改「Esc 先退什么」只改这一个文件。
use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;
use std::sync::Arc;

use winapi::shared::windef::HWND;
use winapi::um::winuser::{GetKeyState, InvalidateRect, SetFocus, VK_CONTROL};

use crate::app::{play_at, step_track, toggle_play};
use crate::audio::Audio;
use crate::layout::Layout;
use crate::render::client_size;
use crate::search_edit::edit_set_text;
use crate::state::{State, View};
use crate::EDIT_HWND;

pub(crate) fn on_key(state: &Rc<RefCell<State>>, audio: &Arc<Audio>, ch: HWND, key: u32) {
// 确认框是模态：除 Esc 外的按键都不该漏到播放/搜索
if (state.borrow().close_ask || state.borrow().pl_delete_ask.is_some()) && key != 0x1B { return; }
match key {
    0x20 => {
        // 空格：恢复态下第一次按会从上次位置起播
        toggle_play(state, audio);
        let (cw, chh) = client_size(ch);
        let l = Layout::new(cw as f32, chh as f32);
        unsafe { InvalidateRect(ch, &l.bar_panel(), 0); }
    }
    0x01 => {
        // Ctrl+A：全选当前页可见曲目（搜索结果页选中搜索结果）
        if unsafe { GetKeyState(VK_CONTROL) } < 0 {
            let mut s = state.borrow_mut();
            for t in s.visible_track_seq() { s.sel.insert(t); }
            s.sel_anchor = s.sel.iter().next().copied();
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
        }
    }
    0x1B => {
        let mut s = state.borrow_mut();
        if s.pl_delete_ask.is_some() {
            s.pl_delete_ask = None;
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        if s.close_ask {
            // Esc = 取消，什么都不发生
            s.close_ask = false;
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        // 设置子页面：Esc 先退回设置根列表
        if s.view == crate::state::View::Settings && s.settings_page != 0 {
            s.settings_page = 0;
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        // 设置首页再按 Esc：关闭设置，回到进入前的视图
        if s.view == crate::state::View::Settings {
            s.nav_back();
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        // 扫描中：Esc 先取消扫描（后台在下一个文件处停）
        if s.scan_running() {
            s.cancel_scan();
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        if !s.sel.is_empty() {
            // Esc 先退多选，再谈关菜单 / 弹窗 / 退沉浸
            s.sel_clear();
            drop(s);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
            return;
        }
        if s.ctx.is_some() {
            // 右键菜单最先关：Esc 只收起菜单，不动视图
            s.ctx = None;
            s.hover_ctx = None;
        } else if s.queue_open {
            // 和其余分支一样只改状态，末尾统一 drop + 重绘
            s.queue_open = false;
        } else if !s.search_query.is_empty() || !s.search_input.is_empty() {
            // escape means "leave the results" before anything else
            s.clear_search();
            unsafe { edit_set_text(""); }
        } else if s.lyric_menu {
            // 歌词显示菜单开着：Esc 先收起菜单，再谈退出沉浸页
            s.lyric_menu = false;
        } else if s.immersive {
            s.immersive = false;
        } else if matches!(s.view, View::Album(_) | View::Artist(_)) {
            s.nav_back();
        } else if matches!(s.view, View::Playlist(_) | View::PlaylistAdd(_)) {
            // 歌单详情 / 添加页：Esc 退回歌单总览（和返回箭头一致）
            s.set_view(View::Playlists);
            s.scroll_list = 0.0;
            s.scroll_list_t = 0.0;
        } else {
            s.set_view(View::Library);
        }
        drop(s);
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
    }
    0x25 | 0x27 => {
        let target = {
            let mut s = state.borrow_mut();
            step_track(&mut s, key == 0x27)
        };
        if let Some(t) = target {
            play_at(state, audio, t);
            unsafe { InvalidateRect(ch, ptr::null(), 0); }
        }
    }
    0x26 | 0x28 => {
        // ↑↓ 音量：步长 0.05，落盘并在底栏显示
        let mut s = state.borrow_mut();
        let v = (s.cfg.volume
            + if key == 0x26 { 0.05 } else { -0.05 })
            .clamp(0.0, 1.0);
        s.cfg.volume = v;
        s.cfg.save();
        s.osd(format!("音量 {}%", (v * 100.0).round() as u32));
        audio.shared.set_volume(v);
        drop(s);
        unsafe { InvalidateRect(ch, ptr::null(), 0); }
    }
    0x06
        // Ctrl+F：on_key 返回的是控制字符 0x06，再确认 Ctrl 确实按下
        if unsafe { GetKeyState(VK_CONTROL) } < 0 => {
            unsafe {
                let e = EDIT_HWND as HWND;
                if !e.is_null() { SetFocus(e); }
            }
        }
    _ => {}
}
}
