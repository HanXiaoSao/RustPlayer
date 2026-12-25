//! 通用悬浮提示：图标键悬浮说明功能，进度条拖拽显示进度时间。
//!
//! 文案只在这里按按钮 id 登记；几何走 `layout.rs`，文字与圆角走 `gfx.rs`。
//! 绘制只读 `State`，不在此处改状态。
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT};

use crate::layout::Layout;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{fill_round, text_center_y, text_w};
use crate::state::{PlayMode, State};
use crate::theme::scale::{F_XS, R_MD, W_REG};
use crate::theme::{c_text2, ga, th};
use crate::ui::ids;

/// 卡片内边距与高度。与菜单同档字号（11/400），不另起一套规格。
const PAD_X: f32 = 10.0;
const CARD_H: f32 = 30.0;

/// 按钮悬浮文案。无文案的按钮（纯导航、菜单项、拖拽区）不弹提示。
fn button_label(btn: u8) -> Option<&'static str> {
    match btn {
        ids::PLAY => Some("播放 / 暂停"),
        ids::PREV => Some("上一首"),
        ids::NEXT => Some("下一首"),
        ids::PLAY_MODE => Some("切换播放模式"),
        ids::VOL_BTN => Some("音量"),
        ids::QUEUE_POPUP => Some("播放队列"),
        ids::BAR_ART => Some("进入沉浸页"),
        ids::THEME => Some("切换深色 / 浅色"),
        ids::SETTINGS_BTN => Some("设置"),
        ids::WIN_MIN => Some("最小化"),
        ids::WIN_MAX => Some("最大化 / 还原"),
        ids::WIN_CLOSE => Some("关闭"),
        ids::PLAY_ALL => Some("播放全部"),
        ids::PL_BACK => Some("返回歌单"),
        ids::ALBUM_PLAY_ALL | ids::PL_PLAY_ALL => Some("播放全部"),
        ids::PL_ADD => Some("添加歌曲"),
        ids::PL_RENAME => Some("重命名歌单"),
        ids::PL_DELETE => Some("删除歌单"),
        ids::PL_NEW => Some("新建歌单"),
        ids::PL_DONE => Some("完成"),
        ids::LOCATE => Some("定位正在播放的歌曲"),
        ids::ADD_FOLDER => Some("添加音乐文件夹"),
        ids::RESCAN => Some("重新扫描曲库"),
        ids::SET_CLOSE => Some("关闭设置"),
        ids::SET_THEME_LIGHT | ids::SET_THEME_DARK => Some("切换深浅主题"),
        ids::SET_REPLAY => Some("音量归一化（ReplayGain）"),
        ids::FOLDERS_FOLD => Some("展开 / 收起文件夹"),
        ids::PLAYLISTS_FOLD => Some("展开 / 收起歌单"),
        ids::QUEUE_CLEAR_POPUP | ids::QUEUE_CLEAR_PAGE => Some("清空播放队列"),
        ids::QUEUE_SAVE => Some("队列保存为歌单"),
        ids::QUEUE_CLOSE | ids::QUEUE_DISMISS => Some("关闭队列"),
        ids::IMM_BACK => Some("返回"),
        ids::LYRIC_MODE => Some("切换歌词显示（原文 / 双语 / 翻译）"),
        ids::PL_SHUFFLE => Some("随机播放歌单"),
        ids::PL_FILTER => Some("筛选歌单"),
        ids::IMM_EXPAND => Some("进入沉浸播放"),
        ids::HERO_PLAY => Some("播放 / 暂停"),
        ids::HERO_ALBUM => Some("查看当前专辑"),
        ids::NAV_BACK => Some("返回"),
        ids::NAV_FORWARD => Some("前进"),
        ids::ARTIST_GRID | ids::ALBUM_GRID => Some("网格视图"),
        ids::ARTIST_LIST | ids::ALBUM_LIST => Some("列表视图"),
        _ => None,
    }
}

/// 当前提示内容：拖动底栏进度条 / 音量条时优先显示数值，其次是悬停的图标键。
/// 进度条 hover 本身不弹提示，只有按下/拖动才出现；沉浸页进度自带时间码，不弹卡片。
fn tip_text(s: &State) -> Option<String> {
    if s.dragging_bar_progress() {
        let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
        let p = s.prog_prev.unwrap_or(0.0);
        let ms = (p * total as f32 * 1000.0).max(0.0) as u64;
        return Some(format!("{}:{:02} / {}:{:02}",
            ms / 60_000, (ms / 1000) % 60, total / 60, total % 60));
    }
    if s.dragging_volume() {
        return Some(format!("音量 {}%", (s.cfg.volume * 100.0).round() as u32));
    }
    if s.hover_btn == ids::PLAY_MODE {
        return Some(match s.play_mode {
            PlayMode::Shuffle => "随机播放".to_string(),
            PlayMode::Single => "单曲循环".to_string(),
            PlayMode::Loop => "列表循环".to_string(),
        });
    }
    if s.hover_btn == ids::VOL_BTN {
        return Some(format!("音量 {}%", (s.cfg.volume * 100.0).round() as u32));
    }
    button_label(s.hover_btn).map(|v| v.to_string())
}

/// 重绘用的保守外框：不量字，按最长文案给固定宽度。
/// 鼠标事件里没有 HDC，用它失效新旧两处，保证 incremental 重绘擦净旧提示。
pub(crate) fn dirty_rect(s: &State, l: &Layout) -> Option<RECT> {
    const MAX_W: f32 = 200.0;
    // elevate 的阴影向卡片外扩 20px，失效区必须一起算上，否则卡片移走后
    // 外圈阴影留在原地，就是用户看到的"没渲染好的一块染色"。
    const SHADOW: i32 = 22;
    let grow = |r: RECT| RECT {
        left: r.left - SHADOW, top: r.top - SHADOW,
        right: r.right + SHADOW, bottom: r.bottom + SHADOW,
    };
    if s.dragging_bar_progress() {
        Some(grow(l.tip_progress_card(s.prog_prev.unwrap_or(0.0), MAX_W, CARD_H)))
    } else if s.dragging_volume() {
        // 音量拖拽的卡片贴在滑轨下方（留在底栏内），不惊动主面板
        Some(grow(l.tip_vol_card(MAX_W, CARD_H)))
    } else if button_label(s.hover_btn).is_some() {
        Some(grow(l.tip_card(s.tip_x, s.tip_y, MAX_W, CARD_H)))
    } else {
        None
    }
}

/// 当前提示的矩形；`None` 表示此刻不该显示。命中与绘制都走这里，避免两处算出不同位置。
pub(crate) unsafe fn rect(s: &State, l: &Layout, hdc: HDC) -> Option<RECT> {
    let txt = tip_text(s)?;
    let w = text_w(hdc, &txt, F_XS, W_REG) as f32 + PAD_X * 2.0;
    if s.dragging_bar_progress() {
        Some(l.tip_progress_card(s.prog_prev.unwrap_or(0.0), w, CARD_H))
    } else if s.dragging_volume() {
        Some(l.tip_vol_card(w, CARD_H))
    } else {
        Some(l.tip_card(s.tip_x, s.tip_y, w, CARD_H))
    }
}

/// 绘制提示卡片。位于整帧最上层（仅低于关闭确认框）。
pub(crate) unsafe fn draw(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let Some(txt) = tip_text(s) else { return; };
    let card = rect(s, l, hdc);
    let Some(r) = card else { return; };
    let (x, y) = (r.left as f32, r.top as f32);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    elevate(g, x, y, w, h, R_MD, Level::Card);
    fill_round(g, x, y, w, h, R_MD, ga(255, th().panel));
    text_center_y(hdc, &txt, x + PAD_X, y + h * 0.5, c_text2(), F_XS, W_REG);
}

/// 轻提示 / OSD：居中贴在底栏上方，自动过期由 `State::step_anim` 清理。
pub(crate) unsafe fn draw_toast(g: *mut c_void, hdc: HDC, s: &State, l: &Layout) {
    let Some(txt) = s.toast.as_deref() else { return; };
    let text_w_px = text_w(hdc, txt, crate::theme::scale::F_SM, crate::theme::scale::W_MED) as f32;
    let w = (text_w_px + 32.0).max(80.0).min((l.w - 40.0).max(80.0));
    let h = 36.0;
    let r = l.toast_card(w, h);
    let (x, y) = (r.left as f32, r.top as f32);
    elevate(g, x, y, w, h, crate::theme::scale::R_LG, Level::Card);
    fill_round(g, x, y, w, h, crate::theme::scale::R_LG, ga(255, th().panel));
    crate::ui::widgets::stroke_round(g, x, y, w, h, crate::theme::scale::R_LG,
                                     crate::theme::g_line2());
    let tw = text_w(hdc, txt, crate::theme::scale::F_SM, crate::theme::scale::W_MED) as f32;
    let shown = crate::render::gfx::ellipsize(hdc, txt, crate::theme::scale::F_SM,
                                              crate::theme::scale::W_MED,
                                              (w - 24.0).max(20.0) as i32);
    let tw2 = if shown == txt { tw } else { text_w(hdc, &shown, crate::theme::scale::F_SM,
                                                   crate::theme::scale::W_MED) as f32 };
    text_center_y(hdc, &shown, x + (w - tw2) * 0.5, y + h * 0.5,
                  crate::theme::c_text(), crate::theme::scale::F_SM,
                  crate::theme::scale::W_MED);
}
