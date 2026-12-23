//! 设置页：整窗覆盖（侧栏 5 页 + 内容区），按设计稿布局：
//! 媒体库 / 外观 / 播放 / 音频 / 关于。
//!
//! 分页状态存在 `State::settings_page`（0..4），不新增 View 变体。
//! 所有可交互控件的位置都由本文件的 `*_btn` / `*_rect` 辅助函数给出，
//! 绘制与命中读同一份几何，页面滚动时一起平移。
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT};

use crate::layout::{rect, rect_hit, Layout};
use crate::render::gfx::{
    clip_begin, clip_end, draw_icon, fill_round, label, text_center_y, text_w,
};
use crate::state::{State, View};
use crate::theme::scale::*;
use crate::theme::{
    c_mute, c_text, c_text2, g_accent, g_accent2, g_bg, g_hover_bg, g_line, g_line2,
    g_on_accent, g_panel, g_panel2, g_sel_bg, g_side, g_text, g_text2, ga, th,
    g_mute,
};
use crate::ui::icons::Icon;
use crate::ui::ids;
use crate::ui::widgets;
use crate::ui::Hit;

/// 设置分页
pub(crate) const PAGE_LIBRARY: u8 = 0;
pub(crate) const PAGE_LOOK: u8 = 1;
pub(crate) const PAGE_PLAYBACK: u8 = 2;
pub(crate) const PAGE_AUDIO: u8 = 3;
pub(crate) const PAGE_ABOUT: u8 = 4;

const HEAD_H: f32 = 74.0;

fn pages() -> [(u8, &'static str, Icon); 5] {
    [
        (PAGE_LIBRARY, "媒体库", Icon::Folder),
        (PAGE_LOOK, "外观", Icon::Palette),
        (PAGE_PLAYBACK, "播放", Icon::Headphone),
        (PAGE_AUDIO, "音频", Icon::Wave),
        (PAGE_ABOUT, "关于", Icon::Info),
    ]
}

// ---------------------------------------------------------------------------
// 几何：绘制与命中共用（y0 = 内容起点，已扣滚动）
// ---------------------------------------------------------------------------
fn lib_folders_y(y0: f32) -> f32 { y0 + HEAD_H }
fn lib_folders_h(n: usize) -> f32 { 50.0 + 54.0 * n as f32 + 14.0 }
fn lib_scan_y(y0: f32, n: usize) -> f32 { lib_folders_y(y0) + lib_folders_h(n) + 18.0 }
fn lib_opts_y(y0: f32, n: usize) -> f32 { lib_scan_y(y0, n) + 150.0 + 18.0 }
fn lib_stats_y(y0: f32, n: usize) -> f32 { lib_opts_y(y0, n) + (20.0 + 56.0 * 3.0) + 18.0 }
fn lib_bottom(y0: f32, n: usize) -> f32 { lib_stats_y(y0, n) + 260.0 }

fn settings_add_folder_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    rect(x + w - 132.0, lib_folders_y(y0) + 12.0, 112.0, 30.0)
}

fn settings_folder_remove_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let ry = lib_folders_y(y0) + 50.0 + i as f32 * 54.0;
    rect(x + w - 40.0, ry + 10.0, 26.0, 26.0)
}
fn settings_scan_btn(l: &Layout, y0: f32, n: usize) -> RECT {
    let x = l.settings_main_x();
    rect(x + 20.0, lib_scan_y(y0, n) + 92.0, 108.0, 34.0)
}
fn lib_opt_switch_btn(l: &Layout, y0: f32, n: usize, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let ry = lib_opts_y(y0, n) + 10.0 + i as f32 * 56.0;
    rect(x + w - 66.0, ry + 17.0, 40.0, 22.0)
}

fn look_theme_y(y0: f32) -> f32 { y0 + HEAD_H }
fn look_accent_y(y0: f32) -> f32 { look_theme_y(y0) + 170.0 + 18.0 }
fn look_detail_y(y0: f32) -> f32 { look_accent_y(y0) + 110.0 + 18.0 }
fn look_bottom(y0: f32) -> f32 { look_detail_y(y0) + 190.0 }
fn settings_theme_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (82.0 * 3.0 + 2.0 * 2.0);
    let y = look_theme_y(y0) + 44.0 + (56.0 - 26.0) * 0.5;
    rect(bx + i as f32 * 84.0, y, 82.0, 26.0)
}
fn settings_density_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (74.0 * 3.0 + 2.0 * 2.0);
    rect(bx + i as f32 * 76.0, look_theme_y(y0) + 100.0 + (56.0 - 26.0) * 0.5, 74.0, 26.0)
}
fn look_detail_switch_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let ry = look_detail_y(y0) + 40.0 + i as f32 * 52.0;
    rect(x + w - 66.0, ry + 17.0, 40.0, 22.0)
}
fn settings_accent_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let x0 = x + w - 22.0 - (5.0 * 22.0 + 4.0 * 10.0);
    let cx = x0 + 11.0 + i as f32 * 32.0;
    let cy = look_accent_y(y0) + 78.0;
    rect(cx - 15.0, cy - 15.0, 30.0, 30.0)
}

fn play_behavior_h() -> f32 { 40.0 + 56.0 * 4.0 + 16.0 }
fn play_mode_y(y0: f32) -> f32 { y0 + HEAD_H + play_behavior_h() + 18.0 }
fn play_fade_y(y0: f32) -> f32 { play_mode_y(y0) + 120.0 + 18.0 }
fn play_close_y(y0: f32) -> f32 { play_fade_y(y0) + 120.0 + 18.0 }
fn play_hotkeys_y(y0: f32) -> f32 { play_close_y(y0) + 120.0 + 18.0 }
fn play_hotkeys_h() -> f32 { 44.0 + 38.0 * 7.0 + 8.0 + 30.0 + 16.0 }
fn play_bottom(y0: f32) -> f32 { play_hotkeys_y(y0) + play_hotkeys_h() }
fn settings_mode_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (84.0 * 3.0 + 2.0 * 2.0);
    rect(bx + i as f32 * 86.0, play_mode_y(y0) + 70.0, 84.0, 26.0)
}
fn settings_fade_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (86.0 * 3.0 + 2.0 * 2.0);
    rect(bx + i as f32 * 88.0, play_fade_y(y0) + 70.0, 86.0, 26.0)
}
fn settings_close_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (92.0 * 3.0 + 2.0 * 2.0);
    rect(bx + i as f32 * 94.0, play_close_y(y0) + 68.0, 92.0, 26.0)
}
/// 播放页的「音量归一化」开关
fn settings_play_replay_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let y = y0 + HEAD_H + 40.0 + 3.0 * 56.0 + (56.0 - 22.0) * 0.5;
    rect(x + w - 66.0, y, 40.0, 22.0)
}
fn play_switch_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let ry = y0 + HEAD_H + 40.0 + i as f32 * 56.0;
    rect(x + w - 66.0, ry + 17.0, 40.0, 22.0)
}
fn hotkey_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let ry = play_hotkeys_y(y0) + 44.0 + i as f32 * 38.0;
    rect(x + w - 22.0 - 156.0, ry + 6.0, 156.0, 26.0)
}
fn hotkey_clear_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let hy = play_hotkeys_y(y0);
    rect(x + 22.0, hy + 44.0 + 38.0 * 7.0 + 8.0, 92.0, 28.0)
}
/// 音频页的「音量归一化」开关
fn settings_audio_replay_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let y = audio_gain_y(y0) + 40.0 + (56.0 - 22.0) * 0.5;
    rect(x + w - 66.0, y, 40.0, 22.0)
}
fn audio_remember_vol_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let y = audio_gain_y(y0) + 40.0 + 56.0 + (56.0 - 22.0) * 0.5;
    rect(x + w - 66.0, y, 40.0, 22.0)
}
fn audio_device_btn(l: &Layout, y0: f32) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    rect(x + w - 22.0 - 150.0, audio_y(y0) + 44.0 + 13.0, 150.0, 30.0)
}
fn audio_buffer_btn(l: &Layout, y0: f32, i: usize) -> RECT {
    let x = l.settings_main_x();
    let w = l.settings_card_w();
    let bx = x + w - 22.0 - (74.0 * 4.0 + 2.0 * 3.0);
    rect(bx + i as f32 * 76.0, audio_y(y0) + 98.0 + 56.0 + 13.0, 74.0, 26.0)
}

fn audio_y(y0: f32) -> f32 { y0 + HEAD_H }
fn audio_gain_y(y0: f32) -> f32 { audio_y(y0) + 236.0 + 18.0 }
fn audio_bottom(y0: f32) -> f32 { audio_gain_y(y0) + 168.0 }

fn about_bottom(y0: f32) -> f32 { y0 + HEAD_H + 210.0 + 18.0 + 150.0 }

/// 当前设置分页内容高度（不含头部 / 底部留白）。
fn content_bottom(s: &State, l: &Layout) -> f32 {
    let y0 = l.settings_view().top as f32;
    match s.settings_page {
        PAGE_LIBRARY => lib_bottom(y0, s.cfg.folders.len()),
        PAGE_LOOK => look_bottom(y0),
        PAGE_PLAYBACK => play_bottom(y0),
        PAGE_AUDIO => audio_bottom(y0),
        _ => about_bottom(y0),
    }
}

/// 设置页滚动上限（滚轮 / 绘制共用）。
pub(crate) fn max_scroll(s: &State, l: &Layout) -> f32 {
    let v = l.settings_view();
    let view_h = (v.bottom - v.top) as f32;
    (content_bottom(s, l) + 32.0 - v.top as f32 - view_h).max(0.0)
}

// ---------------------------------------------------------------------------
// 绘制
// ---------------------------------------------------------------------------
pub(crate) unsafe fn draw_settings(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    // 整窗：主区底色 bg，侧栏 side，中间 1px line
    fill_round(g, 0.0, 0.0, l.w, l.h, 0.0, g_bg());
    fill_round(g, 0.0, 0.0, l.settings_side_w(), l.h, 0.0, g_side());
    fill_round(g, l.settings_side_w() - 1.0, 0.0, 1.0, l.h, 0.0, g_line());

    // 侧栏标题（设计稿 `.set-side h2{font-size:18px;padding:0 12px 22px}`）
    label(hdc, "设置", 26.0, 37.0, 120.0, c_text(), 18, W_BOLD);

    for (i, (page, title, icon)) in pages().iter().enumerate() {
        let r = l.settings_nav(i);
        let active = s.settings_page == *page;
        let hot = s.hover_nav == i as u8 + 1;
        if active || hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 9.0, if active { g_sel_bg() } else { g_hover_bg() });
        }
        let cy = (r.top + r.bottom) as f32 * 0.5;
        draw_icon(g, hdc, *icon, r.left as f32 + 12.0 + 8.5, cy, 17.0,
                  if active { g_accent() } else { g_mute() });
        label(hdc, title, r.left as f32 + 41.0, cy, 120.0,
              if active { c_text() } else { c_text2() }, F_MD,
              if active { W_SEMI } else { W_REG });
    }

    // 右上关闭：圆形按钮 `border:1px line-2; background:panel`，图标 16
    let cb = l.settings_close_btn();
    let hot = s.hover_btn == ids::SET_CLOSE;
    let (cx0, cy0) = (cb.left as f32, cb.top as f32);
    let (cw0, ch0) = ((cb.right - cb.left) as f32, (cb.bottom - cb.top) as f32);
    fill_round(g, cx0, cy0, cw0, ch0, cw0 * 0.5, if hot { g_hover_bg() } else { g_panel() });
    crate::ui::widgets::stroke_round(g, cx0, cy0, cw0, ch0, cw0 * 0.5, g_line2());
    draw_icon(g, hdc, Icon::Close, cx0 + cw0 * 0.5, cy0 + ch0 * 0.5, 16.0,
              if hot { g_text() } else { g_text2() });

    // 内容区
    let v = l.settings_view();
    let clip = clip_begin(g, hdc, v.left as f32, v.top as f32,
                          (v.right - v.left) as f32, (v.bottom - v.top) as f32);
    let x = l.settings_main_x();
    let top = v.top as f32 - s.scroll_list;
    match s.settings_page {
        PAGE_LIBRARY => draw_library(g, hdc, s, x, top, l),
        PAGE_LOOK => draw_look(g, hdc, s, x, top, l),
        PAGE_PLAYBACK => draw_playback(g, hdc, s, x, top, l),
        PAGE_AUDIO => draw_audio(g, hdc, s, x, top, l),
        _ => draw_about(g, hdc, s, x, top, l),
    }
    clip_end(g, hdc, clip);
    let view_h = (v.bottom - v.top) as f32;
    let max = max_scroll(s, l);
    let content_h = (content_bottom(s, l) + 32.0 - v.top as f32).max(view_h);
    crate::ui::scroll::bar(g, l, v.top as f32, view_h,
                           s.scroll_list.clamp(0.0, max), max, content_h,
                           s.scroll_fade, s.scroll_hover);
}

/// 页头：标题 + 说明（设计稿 h3 20/700 顶 0；lead 12/t3 margin-top 6）
unsafe fn page_head(hdc: HDC, x: f32, y: f32, title: &str, sub: &str, w: f32) {
    label(hdc, title, x, y + 13.0, w, c_text(), F_3XL, W_BOLD);
    label(hdc, sub, x, y + 40.0, w, c_mute(), F_SM, W_REG);
}

/// 设置卡片内部左右内边距（设计稿 `.panel{padding:20px 22px}`）。
const CARD_PAD_X: f32 = 22.0;

/// 字节数格式化：1.2 GB / 345 MB / 12 MB
fn fmt_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{:.0} MB", mb)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// 设置行：左侧标题/说明 + 右侧控件区域。返回行高。
///
/// 设计稿 `.srow{padding:13px 0}`：内容高度 13 + 30(两行) + 13 = 56；
/// `.k` 12/500、`.d` 11/400。
unsafe fn setting_row(hdc: HDC, x: f32, y: f32, w: f32, title: &str, sub: &str) -> f32 {
    label(hdc, title, x, y + 18.0, (w - 240.0).max(120.0), c_text(), F_SM, W_MED);
    if !sub.is_empty() {
        label(hdc, sub, x, y + 38.0, (w - 240.0).max(120.0), c_mute(), F_XS, W_REG);
    }
    56.0
}

/// 媒体库
unsafe fn draw_library(g: *mut c_void, hdc: HDC, s: &State, x: f32, y: f32, l: &Layout) {
    let w = l.settings_card_w();
    let n = s.cfg.folders.len();
    page_head(hdc, x, y, "媒体库", "扫描本地文件夹以建立曲库。扫描在后台进行，播放不受影响。", w);

    // 音乐文件夹卡片
    let fy = lib_folders_y(y);
    let folders_h = lib_folders_h(n);
    widgets::card(g, x, fy, w, folders_h, R_LG);
    label(hdc, "音乐文件夹", x + CARD_PAD_X, fy + 26.0, w - 160.0, c_text(), F_MD, W_SEMI);
    widgets::button(g, hdc, settings_add_folder_btn(l, y), widgets::ButtonKind::Primary,
                    "添加文件夹", Some(Icon::Plus), s.hover_btn == ids::ADD_FOLDER,
                    s.pressed_btn == ids::ADD_FOLDER);
    for (i, f) in s.cfg.folders.iter().enumerate() {
        let ry = fy + 50.0 + i as f32 * 54.0;
        fill_round(g, x + 12.0, ry + 6.0, w - 24.0, 1.0, 0.0, g_line());
        draw_icon(g, hdc, Icon::Folder, x + 32.0, ry + 30.0, 20.0, g_mute());
        let name = std::path::Path::new(f).file_name()
            .map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone());
        label(hdc, &name, x + 54.0, ry + 22.0, w - 260.0, c_text(), F_SM, W_MED);
        label(hdc, f, x + 54.0, ry + 40.0, w - 260.0, c_mute(), F_XS, W_REG);
        // 文件夹统计：曲目数 + 总大小
        if let Some(grp) = s.folder_groups().iter().find(|g| g.0 == *f) {
            let bytes: u64 = grp.2.iter().filter_map(|&ti| s.tracks.get(ti))
                .map(|t| t.size).sum();
            let stat = format!("{} 首 · {}", grp.2.len(), fmt_bytes(bytes));
            let sw = text_w(hdc, &stat, F_10, W_REG) as f32;
            let sx = x + w - 50.0 - sw - 16.0;
            fill_round(g, sx, ry + 18.0, sw + 16.0, 20.0, 10.0, g_panel2());
            text_center_y(hdc, &stat, sx + 8.0, ry + 28.0, c_text2(), F_10, W_REG);
        }
        widgets::button(g, hdc, settings_folder_remove_btn(l, y, i), widgets::ButtonKind::Icon,
                        "", Some(Icon::Close), s.hover_folder == Some(i), false);
    }

    // 扫描状态卡片
    let scanning = s.scan_running();
    let sy = lib_scan_y(y, n);
    widgets::card(g, x, sy, w, 150.0, R_LG);
    if scanning {
        let (done, total) = s.scan_counts();
        label(hdc, "正在扫描…", x + 20.0, sy + 26.0, w - 200.0, c_text(), F_MD, W_SEMI);
        label(hdc, &format!("已发现 {done} / {total} 首"), x + 20.0, sy + 48.0,
              w - 200.0, c_mute(), F_XS, W_REG);
        widgets::progress_track(g, x + 20.0, sy + 68.0, w - 40.0, 4.0, s.scan_ratio());
    } else {
        label(hdc, "扫描", x + 20.0, sy + 26.0, w - 200.0, c_text(), F_MD, W_SEMI);
        label(hdc, "后台扫描新增或修改的曲目，界面不会卡顿。", x + 20.0, sy + 48.0,
              w - 200.0, c_mute(), F_XS, W_REG);
    }
    widgets::button(g, hdc, settings_scan_btn(l, y, n),
                    if scanning { widgets::ButtonKind::Secondary } else { widgets::ButtonKind::Primary },
                    if scanning { "取消扫描" } else { "开始扫描" },
                    if scanning { Some(Icon::Close) } else { Some(Icon::Loop) },
                    s.hover_btn == ids::RESCAN, s.pressed_btn == ids::RESCAN);

    // 扫描选项（已接入扫描行为）
    let scan_rows = [
        ("启动时自动扫描", "打开软件时检查新增文件并更新索引", s.cfg.auto_scan),
        ("递归扫描子目录", "包含所选文件夹下所有子目录", s.cfg.scan_recursive),
        ("扫描完成通知", "扫描结束后显示结果提示", s.cfg.scan_notify),
    ];
    let oy = lib_opts_y(y, n);
    let opt_h = 20.0 + 56.0 * scan_rows.len() as f32;
    widgets::card(g, x, oy, w, opt_h, R_LG);
    for (i, (title, sub, on)) in scan_rows.iter().enumerate() {
        let ry = oy + 10.0 + i as f32 * 56.0;
        let _ = setting_row(hdc, x + 20.0, ry, w - 40.0, title, sub);
        let sw = lib_opt_switch_btn(l, y, n, i);
        widgets::switch(g, sw.left as f32, sw.top as f32, *on);
    }

    // 曲库统计 / 最近播放
    let sty = lib_stats_y(y, n);
    widgets::card(g, x, sty, w, 260.0, R_LG);
    label(hdc, "曲库统计", x + 20.0, sty + 24.0, w - 40.0, c_text(), F_MD, W_SEMI);
    let total_secs: u32 = (0..s.tracks.len())
        .filter(|&i| s.is_alive(i))
        .map(|i| s.tracks[i].duration).sum();
    let alive_paths: std::collections::HashSet<&str> = (0..s.tracks.len())
        .filter(|&i| s.is_alive(i))
        .map(|i| s.tracks[i].path.as_str()).collect();
    let played = s.cfg.plays.iter().filter(|p| alive_paths.contains(p.path.as_str())).count();
    let total_plays: u32 = s.cfg.plays.iter()
        .filter(|p| alive_paths.contains(p.path.as_str())).map(|p| p.count).sum();
    label(hdc, &format!("{} 首  ·  {} 张专辑  ·  {} 位歌手",
          s.alive_count(), s.albums.len(), s.artist_groups.len()),
          x + 20.0, sty + 48.0, w - 40.0, c_mute(), F_SM, W_REG);
    label(hdc, &format!("总时长 {}  ·  播放过 {} 首  ·  累计 {} 次",
          fmt_span(total_secs), played, total_plays),
          x + 20.0, sty + 68.0, w - 40.0, c_mute(), F_XS, W_REG);
    let mut top = s.cfg.plays.iter()
        .filter(|p| alive_paths.contains(p.path.as_str()))
        .take(5).cloned().collect::<Vec<_>>();
    top.sort_by_key(|p| std::cmp::Reverse(p.count));
    label(hdc, "最常播放", x + 20.0, sty + 96.0, 120.0, c_text(), F_SM, W_SEMI);
    for (i, p) in top.iter().enumerate() {
        let name = s.tracks.iter().find(|t| t.path == p.path)
            .map(|t| t.title.as_str()).unwrap_or("");
        label(hdc, &format!("{}. {}", i + 1, name), x + 20.0, sty + 118.0 + i as f32 * 22.0,
              w - 120.0, c_text2(), F_XS, W_REG);
        let cnt = format!("{} 次", p.count);
        let cw = text_w(hdc, &cnt, F_10, W_REG) as f32;
        text_center_y(hdc, &cnt, x + w - 22.0 - cw, sty + 118.0 + i as f32 * 22.0,
                      c_mute(), F_10, W_REG);
    }
    label(hdc, "最近播放", x + w * 0.5 + 10.0, sty + 96.0, 120.0, c_text(), F_SM, W_SEMI);
    for (i, path) in s.cfg.recent.iter().take(5).enumerate() {
        let name = s.tracks.iter().find(|t| &t.path == path)
            .map(|t| t.title.as_str()).unwrap_or("");
        label(hdc, &format!("{}. {}", i + 1, name), x + w * 0.5 + 10.0,
              sty + 118.0 + i as f32 * 22.0, w * 0.5 - 32.0, c_text2(), F_XS, W_REG);
    }
}

fn fmt_span(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 { format!("{h} 小时 {m} 分") }
    else if m > 0 { format!("{m} 分") }
    else { format!("{} 秒", secs % 60) }
}

/// 外观
unsafe fn draw_look(g: *mut c_void, hdc: HDC, s: &State, x: f32, y: f32, l: &Layout) {
    let w = l.settings_card_w();
    page_head(hdc, x, y, "外观", "主题、密度与界面细节，让播放器更符合你的习惯。", w);

    let ty = look_theme_y(y);
    widgets::card(g, x, ty, w, 170.0, R_LG);
    label(hdc, "主题", x + 20.0, ty + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    let h = setting_row(hdc, x + 20.0, ty + 44.0, w - 40.0, "配色模式", "选择浅色、深色或跟随系统");
    let dark = crate::theme::is_dark();
    let theme_rects: Vec<RECT> = (0..3).map(|i| settings_theme_btn(l, y, i)).collect();
    let theme_labels = ["浅色", "深色", "跟随系统"];
    let active_theme = if s.cfg.theme_follow { 2 } else if dark { 1 } else { 0 };
    widgets::segmented_group(g, hdc, &theme_rects, &theme_labels, active_theme);
    let h2 = setting_row(hdc, x + 20.0, ty + 100.0, w - 40.0, "界面密度", "影响列表行高与间距");
    let density_items = ["紧凑", "标准", "宽松"];
    let density_rects: Vec<RECT> = (0..3).map(|i| settings_density_btn(l, y, i)).collect();
    let _ = (h2, density_items);
    widgets::segmented_group(g, hdc, &density_rects, &density_items,
                             (s.cfg.density as usize).min(2));
    let _ = h;

    // 强调色（色板右对齐 22px 圆点 + 选中 2px 间隙外环）
    let ay = look_accent_y(y);
    widgets::card(g, x, ay, w, 110.0, R_LG);
    label(hdc, "强调色", x + 20.0, ay + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    label(hdc, "用于播放指示、按钮与选中态的主色调。", x + 20.0, ay + 46.0, w - 40.0,
          c_mute(), F_XS, W_REG);
    const ACCENT_NAMES: [&str; 5] = ["星云紫", "青", "蓝", "橙", "粉"];
    label(hdc, "主色", x + 20.0, ay + 72.0, 120.0, c_text(), F_SM, W_MED);
    let cur_name = ACCENT_NAMES[(s.accent_idx as usize).min(4)];
    label(hdc, &format!("当前：{cur_name}"), x + 20.0, ay + 90.0, 200.0, c_mute(), F_XS, W_REG);
    let x0 = x + w - 22.0 - (5.0 * 22.0 + 4.0 * 10.0);
    for (i, c) in crate::theme::ACCENTS.iter().enumerate() {
        let cx = x0 + 11.0 + i as f32 * 32.0;
        let cyy = ay + 78.0;
        if s.accent_idx == i as u8 {
            // box-shadow: 0 0 0 2px panel, 0 0 0 4px t2
            fill_round(g, cx - 15.0, cyy - 15.0, 30.0, 30.0, 15.0, g_text2());
            fill_round(g, cx - 13.0, cyy - 13.0, 26.0, 26.0, 13.0, g_panel());
        }
        fill_round(g, cx - 11.0, cyy - 11.0, 22.0, 22.0, 11.0, ga(255, c.0));
    }

    // 界面细节
    let dy = look_detail_y(y);
    widgets::card(g, x, dy, w, 190.0, R_LG);
    label(hdc, "界面细节", x + 20.0, dy + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    let rows = [
        ("显示专辑封面", "在列表、播放栏与沉浸页显示封面图", s.cfg.show_covers),
        ("显示 A-Z 索引栏", "在长列表右侧显示字母快速跳转", s.cfg.show_az),
        ("窗口圆角", "Windows 11 下使用系统圆角边框", s.cfg.window_rounded),
    ];
    for (i, (title, sub, on)) in rows.iter().enumerate() {
        let ry = dy + 40.0 + i as f32 * 52.0;
        let _ = setting_row(hdc, x + 20.0, ry, w - 40.0, title, sub);
        let sw = look_detail_switch_btn(l, y, i);
        widgets::switch(g, sw.left as f32, sw.top as f32, *on);
    }
}

/// 播放
unsafe fn draw_playback(g: *mut c_void, hdc: HDC, s: &State, x: f32, y: f32, l: &Layout) {
    let w = l.settings_card_w();
    page_head(hdc, x, y, "播放", "控制曲目如何播放、续播与切歌行为。", w);
    let rows = [
        ("恢复上次播放位置", "重新打开曲目时从上次的位置继续", s.cfg.resume_position),
        ("自动播放下一首", "当前曲目结束后自动接续播放", s.cfg.auto_next),
        ("记住播放模式", "重启后保留上次使用的播放模式", s.cfg.remember_mode),
        ("音量归一化", "依据 ReplayGain 标签统一响度，只衰减不放大", s.cfg.replay_gain),
    ];
    let h = play_behavior_h();
    widgets::card(g, x, y + HEAD_H, w, h, R_LG);
    label(hdc, "播放行为", x + 20.0, y + HEAD_H + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    for (i, (title, sub, on)) in rows.iter().enumerate() {
        let ry = y + HEAD_H + 40.0 + i as f32 * 56.0;
        let _ = setting_row(hdc, x + 20.0, ry, w - 40.0, title, sub);
        let sw = if i == 3 { settings_play_replay_btn(l, y) } else { play_switch_btn(l, y, i) };
        widgets::switch(g, sw.left as f32, sw.top as f32, *on);
    }

    // 默认播放模式
    let my = play_mode_y(y);
    widgets::card(g, x, my, w, 120.0, R_LG);
    label(hdc, "默认播放模式", x + 20.0, my + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    label(hdc, "启动播放器时的初始模式。", x + 20.0, my + 46.0, w - 40.0, c_mute(), F_XS, W_REG);
    let active = match s.play_mode {
        crate::state::PlayMode::Loop => 0,
        crate::state::PlayMode::Single => 1,
        crate::state::PlayMode::Shuffle => 2,
    };
    let mode_labels = ["列表循环", "单曲循环", "随机播放"];
    let mode_rects: Vec<RECT> = (0..3).map(|i| settings_mode_btn(l, y, i)).collect();
    widgets::segmented_group(g, hdc, &mode_rects, &mode_labels, active);

    // 切歌效果（淡入淡出）
    let fy = play_fade_y(y);
    widgets::card(g, x, fy, w, 120.0, R_LG);
    label(hdc, "切歌效果", x + 20.0, fy + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    label(hdc, "切歌与暂停时平滑淡入淡出，避免爆音。", x + 20.0, fy + 46.0, w - 40.0,
          c_mute(), F_XS, W_REG);
    let fade_labels = ["关闭", "150 ms", "300 ms"];
    let fade_rects: Vec<RECT> = (0..3).map(|i| settings_fade_btn(l, y, i)).collect();
    let fade_active = if s.cfg.fade_ms == 0 { 0 } else if s.cfg.fade_ms <= 150 { 1 } else { 2 };
    widgets::segmented_group(g, hdc, &fade_rects, &fade_labels, fade_active);

    // 关闭窗口时
    let cy = play_close_y(y);
    widgets::card(g, x, cy, w, 120.0, R_LG);
    label(hdc, "关闭窗口时", x + 20.0, cy + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    label(hdc, "点窗口关闭键后的行为；最小化到托盘会继续播放。", x + 20.0, cy + 46.0,
          w - 40.0, c_mute(), F_XS, W_REG);
    let close_names = ["每次询问", "最小化到托盘", "直接退出"];
    let close_rects: Vec<RECT> = (0..3).map(|i| settings_close_btn(l, y, i)).collect();
    let close_active = (s.cfg.close_action as usize).min(2);
    widgets::segmented_group(g, hdc, &close_rects, &close_names, close_active);

    // 全局快捷键
    let hy = play_hotkeys_y(y);
    widgets::card(g, x, hy, w, play_hotkeys_h(), R_LG);
    label(hdc, "全局快捷键", x + 22.0, hy + 26.0, w - 44.0, c_text(), F_MD, W_SEMI);
    label(hdc, "点击右侧按键可重新录制；按 Esc 取消。", x + 22.0, hy + 44.0, w - 44.0,
          c_mute(), F_XS, W_REG);
    for a in 0..crate::hotkeys::ACTION_COUNT {
        let ry = hy + 44.0 + 38.0 + a as f32 * 38.0 - 26.0;
        let label_y = ry + 19.0;
        label(hdc, crate::hotkeys::LABELS[a], x + 22.0, label_y, w - 220.0, c_text(), F_SM, W_MED);
        let br = hotkey_btn(l, y, a);
        let recording = s.hotkey_record == Some(a as u8);
        let binding = crate::hotkeys::binding_of(&s.cfg, a);
        let shown = if recording {
            "按下新快捷键…".to_string()
        } else if binding.is_empty() {
            "未设置".to_string()
        } else {
            binding.clone()
        };
        let active_hover = s.hover_btn == ids::HOTKEY_BASE + a as u8;
        fill_round(g, br.left as f32, br.top as f32, (br.right - br.left) as f32,
                   (br.bottom - br.top) as f32, R_MD, g_panel2());
        if recording {
            widgets::stroke_round(g, br.left as f32, br.top as f32,
                                  (br.right - br.left) as f32, (br.bottom - br.top) as f32,
                                  R_MD, g_accent());
        }
        let tc = if recording || active_hover { c_text() }
                 else if binding.is_empty() { c_mute() } else { c_text2() };
        let tw = text_w(hdc, &shown, F_XS, W_MED) as f32;
        text_center_y(hdc, &shown, (br.left + br.right) as f32 * 0.5 - tw * 0.5,
                      (br.top + br.bottom) as f32 * 0.5, tc, F_XS, W_MED);
    }
    let cb = hotkey_clear_btn(l, y);
    widgets::tool_button(g, hdc, cb, "清空全部", None, false,
                         s.hover_btn == ids::HOTKEY_CLEAR);
}

/// 音频
unsafe fn draw_audio(g: *mut c_void, hdc: HDC, s: &State, x: f32, y: f32, l: &Layout) {
    let w = l.settings_card_w();
    page_head(hdc, x, y, "音频", "输出设备与声音质量相关的设置。", w);
    let ay = audio_y(y);
    widgets::card(g, x, ay, w, 236.0, R_LG);
    label(hdc, "输出", x + 20.0, ay + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    let rate = if s.device_rate > 0 { s.device_rate } else { 48000 };
    let ch = if s.device_ch > 0 { s.device_ch } else { 2 };
    let dev_name = if s.cfg.output_device.is_empty() {
        "系统默认".to_string()
    } else {
        crate::render::gfx::ellipsize(hdc, &s.cfg.output_device, F_XS, W_MED, 130)
    };
    let _ = setting_row(hdc, x + 20.0, ay + 44.0, w - 40.0, "输出设备",
                        &format!("{:.1} kHz · {} 声道（点击右侧切换）", rate as f32 / 1000.0, ch));
    let db = audio_device_btn(l, y);
    widgets::button(g, hdc, db, widgets::ButtonKind::Secondary, &dev_name, None,
                    s.hover_btn == ids::SET_AUDIO_DEVICE, false);
    let _ = setting_row(hdc, x + 20.0, ay + 100.0, w - 40.0, "采样率",
                        "按声卡自适应，高采样率会增加 CPU 占用");
    let rate_items = ["44.1 kHz", "48 kHz", "96 kHz"];
    let rate_rects: Vec<RECT> = (0..3).map(|i| {
        let bx = x + w - 22.0 - (74.0 * 3.0 + 2.0 * 2.0);
        rect(bx + i as f32 * 76.0, ay + 111.0, 74.0, 26.0)
    }).collect();
    let rate_active = if rate < 46_000 { 0 } else if rate <= 72_000 { 1 } else { 2 };
    widgets::segmented_group(g, hdc, &rate_rects, &rate_items, rate_active);
    let _ = setting_row(hdc, x + 20.0, ay + 156.0, w - 40.0, "缓冲大小",
                        "越大越不易卡顿，延迟也略高");
    let buf_items = ["默认", "256", "512", "1024"];
    let buf_rects: Vec<RECT> = (0..4).map(|i| audio_buffer_btn(l, y, i)).collect();
    let buf_active = match s.cfg.buffer_size {
        0 => 0,
        256 => 1,
        512 => 2,
        _ => 3,
    };
    widgets::segmented_group(g, hdc, &buf_rects, &buf_items, buf_active);

    let gy = audio_gain_y(y);
    widgets::card(g, x, gy, w, 168.0, R_LG);
    label(hdc, "音量与增益", x + 20.0, gy + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    let rows = [
        ("音量归一化", "依据 ReplayGain 标签统一响度，只衰减不放大", s.cfg.replay_gain),
        ("记住音量", "重启后保留上次的音量大小", s.cfg.remember_volume),
    ];
    for (i, (title, sub, on)) in rows.iter().enumerate() {
        let ry = gy + 40.0 + i as f32 * 56.0;
        let _ = setting_row(hdc, x + 20.0, ry, w - 40.0, title, sub);
        let sw = if i == 0 { settings_audio_replay_btn(l, y) } else { audio_remember_vol_btn(l, y) };
        widgets::switch(g, sw.left as f32, sw.top as f32, *on);
    }
}

/// 关于
unsafe fn draw_about(g: *mut c_void, hdc: HDC, _s: &State, x: f32, y: f32, l: &Layout) {
    let w = l.settings_card_w();
    page_head(hdc, x, y, "关于", "版本信息与支持的能力。", w);
    let cy = y + HEAD_H;

    widgets::card(g, x, cy, w, 210.0, R_LG);
    crate::render::gfx::fill_round_grad(g, x + 22.0, cy + 22.0, 46.0, 46.0, 12.0,
        g_accent(), g_accent2());
    draw_icon(g, hdc, Icon::Disc, x + 45.0, cy + 45.0, 22.0, g_on_accent());
    label(hdc, "RustPlayer", x + 80.0, cy + 38.0, 200.0, c_text(), F_XL, W_BOLD);
    label(hdc, "纯净的本地音乐播放器", x + 80.0, cy + 58.0, 300.0, c_mute(), F_XS, W_REG);
    let infos = [
        ("版本", "0.1.0"),
        ("界面", "Windows 原生自绘"),
        ("运行时依赖", "pinyin · Win32 系统库"),
    ];
    for (i, (k, v)) in infos.iter().enumerate() {
        let ry = cy + 88.0 + i as f32 * 38.0;
        label(hdc, k, x + 24.0, ry + 12.0, 200.0, c_text(), F_SM, W_MED);
        let vw = text_w(hdc, v, F_10, W_REG) as f32;
        fill_round(g, x + w - 24.0 - vw - 18.0, ry + 3.0, vw + 18.0, 20.0, 10.0, g_panel2());
        text_center_y(hdc, v, x + w - 24.0 - vw - 9.0, ry + 13.0, c_text2(), F_10, W_REG);
    }

    let fy = cy + 210.0 + 18.0;
    widgets::card(g, x, fy, w, 150.0, R_LG);
    label(hdc, "支持的格式", x + 20.0, fy + 26.0, w - 40.0, c_text(), F_MD, W_SEMI);
    label(hdc, "由内置解码器提供，无需额外组件。", x + 20.0, fy + 46.0, w - 40.0,
          c_mute(), F_XS, W_REG);
    let rows = [
        ("音频格式", "FLAC · MP3 · M4A · AAC · WAV · OGG Vorbis"),
        ("歌词", "LRC 逐行滚动歌词"),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let ry = fy + 74.0 + i as f32 * 36.0;
        label(hdc, k, x + 20.0, ry + 10.0, 120.0, c_text(), F_SM, W_MED);
        let vw = text_w(hdc, v, F_10, W_REG) as f32;
        fill_round(g, x + w - 24.0 - vw - 18.0, ry + 1.0, vw + 18.0, 20.0, 10.0,
                   ga(46, th().accent));
        text_center_y(hdc, v, x + w - 24.0 - vw - 9.0, ry + 11.0,
                      crate::theme::c_accent(), F_10, W_REG);
    }
}

// ---------------------------------------------------------------------------
// 命中
// ---------------------------------------------------------------------------
pub(crate) fn hit_settings(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if s.view != View::Settings {
        return false;
    }
    // 侧栏分页切换
    for (i, (page, _, _)) in pages().iter().enumerate() {
        if rect_hit(&l.settings_nav(i), x, y) {
            h.nav = i as u8 + 1;
            h.btn = ids::SET_PAGE_BASE + *page;
            return true;
        }
    }
    if rect_hit(&l.settings_close_btn(), x, y) {
        h.btn = ids::SET_CLOSE;
        return true;
    }
    // 顶部空白条：拖动窗口（设置页没有顶栏，保留一个窄的可拖拽标题区）
    if y < 30.0 {
        h.btn = ids::CAPTION;
        return true;
    }
    // 内容区控件：只命中当前分页，且跟随滚动偏移
    let v = l.settings_view();
    if !(x >= v.left as f32 && x < v.right as f32 && y >= v.top as f32 && y < v.bottom as f32) {
        return true;
    }
    let y0 = v.top as f32 - s.scroll_list;
    let n = s.cfg.folders.len();
    match s.settings_page {
        PAGE_LIBRARY => {
            if rect_hit(&settings_add_folder_btn(l, y0), x, y) {
                h.btn = ids::ADD_FOLDER;
            } else if rect_hit(&settings_scan_btn(l, y0, n), x, y) {
                h.btn = ids::RESCAN;
            } else {
                let mut found = false;
                for i in 0..3 {
                    if rect_hit(&lib_opt_switch_btn(l, y0, n, i), x, y) {
                        h.btn = ids::SET_OPT_BASE + i as u8;
                        found = true;
                        break;
                    }
                }
                if !found {
                    for i in 0..n {
                        if rect_hit(&settings_folder_remove_btn(l, y0, i), x, y) {
                            h.folder = Some(i);
                            break;
                        }
                    }
                }
            }
        }
        PAGE_LOOK => {
            if rect_hit(&settings_theme_btn(l, y0, 0), x, y) {
                h.btn = ids::SET_THEME_LIGHT;
            } else if rect_hit(&settings_theme_btn(l, y0, 1), x, y) {
                h.btn = ids::SET_THEME_DARK;
            } else if rect_hit(&settings_theme_btn(l, y0, 2), x, y) {
                h.btn = ids::SET_THEME_SYSTEM;
            } else {
                let mut found = false;
                for i in 0..3 {
                    if rect_hit(&settings_density_btn(l, y0, i), x, y) {
                        h.btn = ids::SET_DENSITY_BASE + i as u8;
                        found = true;
                        break;
                    }
                    if rect_hit(&look_detail_switch_btn(l, y0, i), x, y) {
                        let ids3 = [ids::SET_SHOW_COVERS, ids::SET_SHOW_AZ, ids::SET_ROUNDED];
                        h.btn = ids3[i];
                        found = true;
                        break;
                    }
                }
                if !found {
                    for i in 0..crate::theme::ACCENTS.len() {
                        if rect_hit(&settings_accent_btn(l, y0, i), x, y) {
                            h.btn = ids::SET_ACCENT_BASE + i as u8;
                            break;
                        }
                    }
                }
            }
        }
        PAGE_PLAYBACK => {
            let mut found = false;
            for i in 0..3 {
                if rect_hit(&settings_mode_btn(l, y0, i), x, y) {
                    h.btn = ids::SET_MODE_BASE + i as u8;
                    found = true;
                    break;
                }
                if rect_hit(&settings_fade_btn(l, y0, i), x, y) {
                    h.btn = ids::SET_FADE_BASE + i as u8;
                    found = true;
                    break;
                }
                if rect_hit(&settings_close_btn(l, y0, i), x, y) {
                    let ids3 = [ids::CLOSE_ASK, ids::CLOSE_TRAY, ids::CLOSE_QUIT];
                    h.btn = ids3[i];
                    found = true;
                    break;
                }
            }
            if !found {
                if rect_hit(&settings_play_replay_btn(l, y0), x, y) {
                    h.btn = ids::SET_REPLAY;
                } else if rect_hit(&hotkey_clear_btn(l, y0), x, y) {
                    h.btn = ids::HOTKEY_CLEAR;
                } else {
                    for i in 0..4 {
                        if rect_hit(&play_switch_btn(l, y0, i), x, y) {
                            let ids4 = [ids::SET_RESUME_POS, ids::SET_AUTO_NEXT,
                                        ids::SET_REMEMBER_MODE, ids::SET_REPLAY];
                            h.btn = ids4[i];
                            break;
                        }
                    }
                    for a in 0..crate::hotkeys::ACTION_COUNT {
                        if rect_hit(&hotkey_btn(l, y0, a), x, y) {
                            h.btn = ids::HOTKEY_BASE + a as u8;
                            break;
                        }
                    }
                }
            }
        }
        PAGE_AUDIO => {
            if rect_hit(&audio_device_btn(l, y0), x, y) {
                h.btn = ids::SET_AUDIO_DEVICE;
            } else if rect_hit(&audio_remember_vol_btn(l, y0), x, y) {
                h.btn = ids::SET_REMEMBER_VOL;
            } else if rect_hit(&settings_audio_replay_btn(l, y0), x, y) {
                h.btn = ids::SET_REPLAY;
            } else {
                for i in 0..4 {
                    if rect_hit(&audio_buffer_btn(l, y0, i), x, y) {
                        h.btn = ids::SET_BUFFER_BASE + i as u8;
                        break;
                    }
                }
            }
        }
        _ => {}
    }
    true
}
