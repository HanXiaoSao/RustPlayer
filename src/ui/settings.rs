//! 设置页：**根列表 + 独立子页面**。
//!
//! 布局跟主流播放器一致：根页只列设置项，点进去才是真正的设置界面，
//! 每个设置项各自独立、互不干扰（扫描音乐 / 主题 / 播放 / 关闭窗口）。
//!
//! 子页面编号存在 `State::settings_page`，**不新增 View 变体** —— 免得
//! 「哪些视图没有歌曲行」这类判断散落在二十多个地方（§7.3）。
use std::ptr;

use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;

use crate::layout::{rect_hit, Layout};
use crate::render::gfx::{
    clip_begin, clip_end, fill_round, label, label_top, rounded_path, text, text_center_y, text_right,
    GdipCreatePen1, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath,
};
use crate::state::{State, View};
use crate::theme::{
    c_faint, c_mute, c_text, c_text2, g_accent, g_dim, g_mute, g_text, ga, hov, is_dark, th,
    DARK_T, LIGHT_T, SCHEMES,
};
use crate::ui::Hit;
use crate::ui::ids;

/// 设置子页面编号（与 `State::settings_page` 一致）
pub(crate) const PAGE_ROOT: u8 = 0;
pub(crate) const PAGE_SCAN: u8 = 1;
pub(crate) const PAGE_THEME: u8 = 2;
pub(crate) const PAGE_PLAYBACK: u8 = 3;
pub(crate) const PAGE_CLOSE: u8 = 4;

/// 根页的四个设置项：显示顺序
const ROOT_ITEMS: [&str; 4] = ["扫描音乐", "主题", "播放", "关闭窗口"];
/// 根页每一行对应的按钮 id（20 已被「添加文件夹」占用，这里跳开）
const ROOT_BTNS: [u8; 4] = [ids::SET_SCAN, ids::SET_THEME, ids::SET_PLAY, ids::SET_CLOSE];
/// 子页面左上角「返回」
const BTN_BACK: u8 = ids::SET_BACK;
/// 主题格子的**悬停** id（只用于 hover 高亮；点击走 `Hit.scheme`，不占 btn id）。
/// 84 起是从未分配过的号段——上次用 24..29 撞了 26/28/29，教训在这里。
const HOVER_SCHEME0: u8 = 84;

pub(crate) unsafe fn draw_settings(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    match s.settings_page {
        PAGE_SCAN => draw_scan(g, hdc, s, l),
        PAGE_THEME => draw_theme(g, hdc, s, l),
        PAGE_PLAYBACK => draw_playback(g, hdc, s, l),
        PAGE_CLOSE => draw_close(g, hdc, s, l),
        _ => draw_root(g, hdc, s, l),
    }
}

/// 子页面顶部：左上「‹ 返回」+ 标题。返回键和标题都在内容区里，
/// 不占侧栏；命中 id 与绘制共用同一个矩形。
unsafe fn sub_header(g: *mut c_void, hdc: HDC, s: &State, l: &Layout, title: &str) {
    let b = l.settings_back_btn();
    let hot = s.hover_btn == BTN_BACK;
    let press = s.pressed_btn == BTN_BACK;
    if hot || press {
        fill_round(g, b.left as f32, b.top as f32, (b.right - b.left) as f32,
                   (b.bottom - b.top) as f32, 8.0,
                   crate::theme::control_fill(hot, press));
    }
    let (cx, cy) = ((b.left + b.right) as f32 * 0.5, (b.top + b.bottom) as f32 * 0.5);
    let col = if hot { g_text() } else { g_dim() };
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(col, 1.6, 2, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, cx + 2.5, cy - 5.0, cx - 2.5, cy);
        GdipDrawLine(g, pen, cx - 2.5, cy, cx + 2.5, cy + 5.0);
        GdipDeletePen(pen);
    }
    // 标题与返回键垂直居中（返回键 30 高，中心在 main_y + 27）
    text_center_y(hdc, title, l.settings_sub_title_x(), l.main_y + 27.0, c_text(), 20, 700);
}

/// 根页：一行一个设置项，右侧副标题说明当前状态，右边一个「›」表示可进入
unsafe fn draw_root(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    text(hdc, "设置", (l.main_x + 4.0) as i32, (l.main_y + 6.0) as i32, c_text(), 22, 700);
    text(hdc, "外观  ·  播放  ·  曲库", (l.main_x + 4.0) as i32,
         (l.main_y + 42.0) as i32, c_mute(), 11, 400);

    let subs = [
        format!("{} 个文件夹  ·  {} 首歌", s.cfg.folders.len(), s.alive_count()),
        format!("{}  ·  {}", crate::theme::scheme().name, if is_dark() { "深色" } else { "浅色" }),
        if s.cfg.replay_gain { "音量均衡 已开启" } else { "音量均衡 未开启" }.to_string(),
        match s.cfg.close_action {
            1 => "最小化到托盘".to_string(),
            2 => "直接退出".to_string(),
            _ => "每次询问".to_string(),
        },
    ];

    for i in 0..ROOT_ITEMS.len() {
        let r = l.settings_root_row(i);
        let hot = s.hover_btn == ROOT_BTNS[i];
        // 静息也有一层极淡的卡片底（分组感更强），悬停再加深一档
        fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                   (r.bottom - r.top) as f32, 10.0, if hot { hov(16) } else { hov(6) });
        text(hdc, ROOT_ITEMS[i], r.left + 16, r.top + 8,
             c_text(), 13, 600);
        label_top(hdc, &subs[i], (r.left + 16) as f32, (r.top + 26) as f32,
                  ((r.right - r.left - 40) as f32).max(60.0), c_mute(), 11, 400);
        // 右侧的进入箭头
        let ax = (r.right - 18) as f32;
        let ay = (r.top + r.bottom) as f32 * 0.5;
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(if hot { g_text() } else { g_mute() }, 1.4, 2, &mut pen) == 0
            && !pen.is_null() {
            GdipDrawLine(g, pen, ax - 3.0, ay - 5.0, ax + 2.0, ay);
            GdipDrawLine(g, pen, ax + 2.0, ay, ax - 3.0, ay + 5.0);
            GdipDeletePen(pen);
        }
    }
}

/// 扫描音乐：添加文件夹 / 重新扫描 / 已添加列表
unsafe fn draw_scan(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    sub_header(g, hdc, s, l, "扫描音乐");

    // primary: add a folder
    let b = l.settings_add_btn();
    let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
    let hot = s.hover_btn == ids::ADD_FOLDER;
    let press = s.pressed_btn == ids::ADD_FOLDER;
    fill_round(g, b.left as f32, b.top as f32, bw, bh, bh * 0.5,
               if press { ga(190, th().accent) }
               else if hot { ga(255, th().accent) } else { ga(236, th().accent) });
    let (pcx, pcy) = (b.left as f32 + 24.0, b.top as f32 + bh * 0.5);
    fill_round(g, pcx - 5.0, pcy - 1.0, 10.0, 2.0, 1.0, ga(255, th().on_accent));
    fill_round(g, pcx - 1.0, pcy - 5.0, 2.0, 10.0, 1.0, ga(255, th().on_accent));
    text(hdc, "添加音乐文件夹", b.left + 38, (b.top as f32 + 11.0) as i32,
         ga(255, th().on_accent), 11, 600);

    // secondary: rescan
    let r2 = l.settings_rescan_btn();
    let (rw, rh) = ((r2.right - r2.left) as f32, (r2.bottom - r2.top) as f32);
    let r2hot = s.hover_btn == ids::RESCAN;
    let r2press = s.pressed_btn == ids::RESCAN;
    fill_round(g, r2.left as f32, r2.top as f32, rw, rh, rh * 0.5,
               if r2press { hov(36) } else if r2hot { hov(26) } else { hov(14) });
    // 扫描中这个键就是取消：不新增按钮，命中区与 id 都不变
    let r2label = if s.scan_running() { "取消扫描" } else { "重新扫描" };
    text(hdc, r2label, r2.left + 20, (r2.top as f32 + 11.0) as i32,
         if r2hot { c_text() } else { c_text2() }, 11, 600);

    text(hdc, "已添加的文件夹", (l.main_x + 4.0) as i32, (l.main_y + 150.0) as i32,
         c_faint(), 10, 600);

    if s.cfg.folders.is_empty() {
        text(hdc, "还没有添加任何文件夹", (l.main_x + 4.0) as i32,
             (l.main_y + 180.0) as i32, c_mute(), 12, 400);
        text(hdc, "添加后立即扫描；文件夹会写进配置，下次启动自动恢复曲库",
             (l.main_x + 4.0) as i32, (l.main_y + 204.0) as i32, c_faint(), 11, 400);
    }

    let n = s.cfg.folders.len();
    let sc = s.scroll_list.clamp(0.0, l.settings_max_scroll(n));
    let (lt, lb) = (l.settings_list_top(), l.settings_list_top() + l.settings_list_h());
    let clip = clip_begin(g, hdc, l.main_x + 4.0, lt, l.main_w - 8.0, lb - lt);
    for i in 0..n {
        let r = l.settings_row(i);
        let top = r.top as f32 - sc;
        let bottom = r.bottom as f32 - sc;
        if bottom < lt || top > lb { continue; }
        let (rw2, rh2) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        fill_round(g, r.left as f32, top, rw2, rh2, 10.0, hov(12));

        // folder mark: tab + body
        let fx = r.left as f32 + 20.0;
        let fy = top + rh2 * 0.5;
        fill_round(g, fx - 7.0, fy - 6.0, 5.0, 4.0, 1.5, g_dim());
        fill_round(g, fx - 7.0, fy - 4.0, 14.0, 10.0, 2.0, g_dim());

        let text_w_max = (rw2 - 92.0).max(60.0);
        label(hdc, &s.cfg.folders[i], (r.left + 36) as f32, top + rh2 * 0.5,
              text_w_max, c_text2(), 11, 400);

        // remove
        let xcx = r.right as f32 - 22.0;
        let xcy = top + rh2 * 0.5;
        let xhot = s.hover_folder == Some(i);
        if xhot {
            fill_round(g, xcx - 12.0, xcy - 12.0, 24.0, 24.0, 6.0, hov(24));
        }
        let xcol = if xhot { g_text() } else { g_mute() };
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(xcol, 1.4, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawLine(g, pen, xcx - 4.0, xcy - 4.0, xcx + 4.0, xcy + 4.0);
            GdipDrawLine(g, pen, xcx + 4.0, xcy - 4.0, xcx - 4.0, xcy + 4.0);
            GdipDeletePen(pen);
        }
    }
    clip_end(g, hdc, clip);
}

/// 主题：配色方案宫格。点一下即时生效并落盘。
unsafe fn draw_theme(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    sub_header(g, hdc, s, l, "主题");
    text(hdc, "整套配色的主色与背景色（铃音 / 椒盐 那种）", (l.main_x + 4.0) as i32,
         (l.main_y + 62.0) as i32, c_mute(), 11, 400);

    let cur = crate::theme::scheme_index();
    let dark = is_dark();
    let base = if dark { DARK_T.page } else { LIGHT_T.page };
    for (i, sc) in SCHEMES.iter().enumerate() {
        let r = l.settings_theme_cell(i);
        let hot = s.hover_btn == HOVER_SCHEME0 + i as u8;
        let on = i == cur;
        let (rw, rh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let accent = if dark { sc.accent_dark } else { sc.accent_light };
        let _ = base;
        // 扁平化后方案只提供主色：卡片表面统一用弹层底色，靠主色块区分
        let bg = if dark { (0x1C, 0x1C, 0x21) } else { (0xFF, 0xFF, 0xFF) };
        fill_round(g, r.left as f32, r.top as f32, rw, rh, 12.0,
                   crate::theme::ga(255, bg));
        // 一圈极淡描边，卡片更利落
        let mut bpen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(hov(26), 1.0, 2, &mut bpen) == 0 && !bpen.is_null() {
            let bp = rounded_path(r.left as f32 + 0.5, r.top as f32 + 0.5, rw - 1.0, rh - 1.0, 12.0);
            GdipDrawPath(g, bpen, bp);
            GdipDeletePath(bp);
            GdipDeletePen(bpen);
        }
        if on {
            // 选中态使用当前深浅模式下的方案色，避免浅色模式仍拿深色主色绘制。
            fill_round(g, r.left as f32 + 1.0, r.top as f32 + 1.0, rw - 2.0, rh - 2.0, 12.0,
                       crate::theme::ga(32, accent));
            let (cx, cy) = (r.right as f32 - 18.0, r.top as f32 + 18.0);
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(crate::theme::ga(255, accent), 1.8, 2, &mut pen) == 0
                && !pen.is_null() {
                GdipDrawLine(g, pen, cx - 4.0, cy, cx - 1.0, cy + 3.5);
                GdipDrawLine(g, pen, cx - 1.0, cy + 3.5, cx + 4.5, cy - 3.5);
                GdipDeletePen(pen);
            }
        } else if hot {
            fill_round(g, r.left as f32, r.top as f32, rw, rh, 12.0, hov(10));
        }
        // 主色条 + 深浅两版
        fill_round(g, r.left as f32 + 14.0, r.top as f32 + 14.0, 26.0, 26.0, 13.0,
                   crate::theme::ga(255, sc.accent_dark));
        fill_round(g, r.left as f32 + 46.0, r.top as f32 + 14.0, 26.0, 26.0, 13.0,
                   crate::theme::ga(255, sc.accent_light));
        text(hdc, sc.name, r.left + 14, r.top + 50,
             if on { c_text() } else { c_text2() }, 13, 600);
        text(hdc, if on { "使用中" } else { sc.id }, r.left + 14,
             r.top + 72, if on { c_mute() } else { c_faint() }, 10, 400);
    }
}

/// 播放：ReplayGain + 播放统计
unsafe fn draw_playback(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    sub_header(g, hdc, s, l, "播放");

    let tb = l.settings_rg_toggle();
    let ton = s.cfg.replay_gain;
    let thot = s.hover_btn == ids::REPLAY_GAIN;
    if thot {
        fill_round(g, tb.left as f32, tb.top as f32, (tb.right - tb.left) as f32,
                   (tb.bottom - tb.top) as f32, 8.0, hov(14));
    }
    let (bx, by) = (tb.left as f32 + 12.0, (tb.top + tb.bottom) as f32 * 0.5);
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(if ton { g_accent() } else { g_mute() }, 1.4, 2, &mut pen) == 0
        && !pen.is_null() {
        let p = rounded_path(bx - 7.0, by - 7.0, 14.0, 14.0, 3.0);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
        GdipDeletePen(pen);
    }
    if ton {
        let mut p2: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(g_accent(), 1.8, 2, &mut p2) == 0 && !p2.is_null() {
            GdipDrawLine(g, p2, bx - 3.5, by, bx - 0.5, by + 3.5);
            GdipDrawLine(g, p2, bx - 0.5, by + 3.5, bx + 4.5, by - 3.5);
            GdipDeletePen(p2);
        }
    }
    text_center_y(hdc, "音量均衡（ReplayGain）", bx + 16.0, by,
                  if ton { c_text() } else { c_text2() }, 11, 400);
    text(hdc, "按标签把响度压到同一水平；只衰减不放大，不会削波",
         (l.main_x + 4.0) as i32, (tb.bottom as f32 + 4.0) as i32, c_faint(), 10, 400);

    // ---- 播放统计 ----------------------------------------------------
    let sy = l.main_y + 160.0;
    if sy + 40.0 < l.main_y + l.main_h {
        text(hdc, "播放统计", (l.main_x + 4.0) as i32, sy as i32, c_text2(), 12, 700);
        let top = s.top_played(5);
        if top.is_empty() {
            text(hdc, "还没有播放记录，放几首就会出现在这里",
                 (l.main_x + 4.0) as i32, (sy + 26.0) as i32, c_faint(), 11, 400);
        } else {
            for (i, (title, n)) in top.iter().enumerate() {
                let y = sy + 26.0 + i as f32 * 22.0;
                if y + 16.0 > l.main_y + l.main_h { break; }
                label_top(hdc, title, l.main_x + 4.0, y, 300.0, c_text2(), 11, 400);
                text_right(hdc, &format!("{} 次", n), (l.main_x + 380.0) as i32,
                           y as i32, c_faint(), 10, 400);
            }
        }
    }
}

/// 关闭窗口：点关闭键时做什么
unsafe fn draw_close(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    sub_header(g, hdc, s, l, "关闭窗口");
    text(hdc, "点窗口右上角的关闭键时", (l.main_x + 4.0) as i32,
         (l.main_y + 62.0) as i32, c_mute(), 11, 400);
    const CLOSE_OPTS: [&str; 3] = ["每次询问", "最小化到托盘（后台继续播放）", "直接退出"];
    for (i, label) in CLOSE_OPTS.iter().enumerate() {
        let r = l.settings_close_opt(i);
        let active = s.cfg.close_action as usize == i;
        let hot = s.hover_btn == ids::CLOSE_ASK + i as u8;
        if active || hot {
            fill_round(g, r.left as f32, r.top as f32, (r.right - r.left) as f32,
                       (r.bottom - r.top) as f32, 8.0,
                       if active { ga(28, th().accent) } else { hov(14) });
        }
        let (dx, dy) = (r.left as f32 + 14.0, (r.top + r.bottom) as f32 * 0.5);
        if active {
            fill_round(g, dx - 4.0, dy - 4.0, 8.0, 8.0, 4.0, g_accent());
        } else {
            let mut pen: *mut c_void = ptr::null_mut();
            if GdipCreatePen1(g_mute(), 1.3, 2, &mut pen) == 0 && !pen.is_null() {
                let p = rounded_path(dx - 4.5, dy - 4.5, 9.0, 9.0, 4.5);
                GdipDrawPath(g, pen, p);
                GdipDeletePath(p);
                GdipDeletePen(pen);
            }
        }
        text_center_y(hdc, label, dx + 14.0, dy,
                      if active { c_text() } else { c_text2() }, 11,
                      if active { 600 } else { 400 });
    }
}

/// 设置页命中。根页点行进子页，子页各自的控件各管各的。
pub(crate) fn hit_settings(s: &State, l: &Layout, x: f32, y: f32, h: &mut Hit) -> bool {
    if s.view != View::Settings {
        return false;
    }
    match s.settings_page {
        PAGE_SCAN => {
            if rect_hit(&l.settings_add_btn(), x, y) {
                h.btn = ids::ADD_FOLDER;
            } else if rect_hit(&l.settings_rescan_btn(), x, y) {
                h.btn = ids::RESCAN;
            }
            let n = s.cfg.folders.len();
            let sc = s.scroll_list.clamp(0.0, l.settings_max_scroll(n));
            let (lt, lb) = (l.settings_list_top(), l.settings_list_top() + l.settings_list_h());
            if y >= lt && y <= lb {
                for i in 0..n {
                    let mut r = l.settings_remove(i);
                    r.top -= sc as i32;
                    r.bottom -= sc as i32;
                    if rect_hit(&r, x, y) { h.folder = Some(i); break; }
                }
            }
        }
        PAGE_THEME => {
            for i in 0..SCHEMES.len() {
                if rect_hit(&l.settings_theme_cell(i), x, y) {
                    // 悬停反馈走 hover_btn（84+，空闲号段）；**选择本身走
                    // Hit.scheme** —— 不占 btn id，避免再撞号
                    h.scheme = Some(i);
                    h.btn = HOVER_SCHEME0 + i as u8;
                    break;
                }
            }
        }
        PAGE_PLAYBACK => {
            if rect_hit(&l.settings_rg_toggle(), x, y) { h.btn = ids::REPLAY_GAIN; }
        }
        PAGE_CLOSE => {
            for i in 0..3 {
                if rect_hit(&l.settings_close_opt(i), x, y) { h.btn = ids::CLOSE_ASK + i as u8; }
            }
        }
        _ => {
            for (i, id) in ROOT_BTNS.iter().enumerate() {
                if rect_hit(&l.settings_root_row(i), x, y) { h.btn = *id; break; }
            }
        }
    }
    // 子页面左上角的返回键（根页没有）
    if s.settings_page != PAGE_ROOT && rect_hit(&l.settings_back_btn(), x, y) {
        h.btn = BTN_BACK;
    }
    true
}
