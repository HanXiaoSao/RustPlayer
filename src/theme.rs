//! 设计令牌唯一出口：色板 / 字号 / 圆角 / 阴影 / 透明度。
//!
//! 全部界面统一使用 `bg/side/panel/t1..t3/accent` 这组语义令牌，没有第二套颜色。
//! 文字色出口是 `c_*`（COLORREF），填充/描边出口是 `g_*`（ARGB）——两者不能混用。
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

// ARGB packer for GDI+ (alpha first).
pub(crate) const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

// ---------------------------------------------------------------------------
// 设计标尺（Design tokens）
// ---------------------------------------------------------------------------

pub(crate) mod scale {
    // 圆角
    pub(crate) const R_SM: f32 = 6.0;
    pub(crate) const R_MD: f32 = 8.0;
    pub(crate) const R_LG: f32 = 12.0;
    pub(crate) const R_XL: f32 = 14.0;
    pub(crate) const R_2XL: f32 = 16.0;

    // 字号阶梯（小于 11 在 ClearType 下会发虚）
    pub(crate) const F_10: i32 = 10;
    pub(crate) const F_XS: i32 = 11;
    pub(crate) const F_SM: i32 = 12;
    pub(crate) const F_MD: i32 = 13;
    pub(crate) const F_LG: i32 = 14;
    pub(crate) const F_XL: i32 = 16;
    pub(crate) const F_2XL: i32 = 17;
    pub(crate) const F_3XL: i32 = 20;
    pub(crate) const F_4XL: i32 = 23;
    pub(crate) const F_HERO: i32 = 25;
    pub(crate) const F_DETAIL: i32 = 34;
    /// 沉浸页：歌名 / 当前歌词 / 邻近歌词 / 其他歌词
    pub(crate) const F_IMM_TITLE: i32 = 21;
    pub(crate) const F_LYRIC_CUR: i32 = 23;
    pub(crate) const F_LYRIC_NEAR: i32 = 17;
    pub(crate) const F_LYRIC: i32 = 14;

    // 字重
    pub(crate) const W_REG: i32 = 400;
    pub(crate) const W_MED: i32 = 500;
    pub(crate) const W_SEMI: i32 = 600;
    pub(crate) const W_BOLD: i32 = 700;
}

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
pub(crate) struct Theme {
    // ---- 新语义令牌 ----
    /// 整窗底
    pub(crate) bg: (u8, u8, u8),
    /// 侧栏 / 设置侧栏底
    pub(crate) side: (u8, u8, u8),
    /// 卡片 / 播放栏 / 搜索框底
    pub(crate) panel: (u8, u8, u8),
    /// 次级面板（分段控件底、内部卡片）
    pub(crate) panel2: (u8, u8, u8),
    /// 悬停叠层（ARGB）
    pub(crate) hover_a: u32,
    /// 选中 / 激活叠层（ARGB）
    pub(crate) active_a: u32,
    /// 1px 分割线（ARGB）
    pub(crate) line_a: u32,
    /// 强一档描边（ARGB）
    pub(crate) line2_a: u32,
    pub(crate) t1: (u8, u8, u8),
    pub(crate) t2: (u8, u8, u8),
    pub(crate) t3: (u8, u8, u8),
    pub(crate) accent: (u8, u8, u8),
    pub(crate) accent2: (u8, u8, u8),
    pub(crate) accent_soft: u32,
    pub(crate) on_accent: (u8, u8, u8),
    pub(crate) shadow_rgb: (u8, u8, u8),
    pub(crate) shadow_a: u8,
    pub(crate) scrim: u8,
    pub(crate) close_hover: (u8, u8, u8),
    pub(crate) chip_a: u8,

    // ---- 语义令牌之外仍然独立的几项 ----
    /// 滚动条滑块（空闲 / 悬停）：与任何文字色都不同，单独一组。
    pub(crate) scroll: (u8, u8, u8),
    pub(crate) scroll_hot: (u8, u8, u8),
    /// 叠层墨色：`hov()` 在底色上叠 hover / 分隔线时用（深色叠白、浅色叠黑）。
    pub(crate) ink: (u8, u8, u8),
    /// 沉浸页压暗底色（深色压黑、浅色压白）。
    pub(crate) scrim_rgb: (u8, u8, u8),
}

pub(crate) static DARK_T: Theme = Theme {
    bg: (0x0B, 0x0C, 0x11),
    side: (0x0E, 0x10, 0x16),
    panel: (0x14, 0x17, 0x20),
    panel2: (0x19, 0x1D, 0x27),
    hover_a: argb(14, 255, 255, 255),
    active_a: argb(23, 255, 255, 255),
    line_a: argb(19, 255, 255, 255),
    line2_a: argb(33, 255, 255, 255),
    t1: (0xF6, 0xF7, 0xFB),
    t2: (0xAA, 0xB0, 0xC0),
    t3: (0x6E, 0x74, 0x86),
    accent: (0x7C, 0x5C, 0xFF),
    accent2: (0x3E, 0xC8, 0xC4),
    accent_soft: argb(36, 0x7C, 0x5C, 0xFF),
    on_accent: (0xFF, 0xFF, 0xFF),
    shadow_rgb: (0, 0, 0),
    shadow_a: 40,
    scrim: 128,
    close_hover: (0xE0, 0x48, 0x3C),
    chip_a: 12,

    scroll: (0x3A, 0x3A, 0x42),
    scroll_hot: (0x5A, 0x5A, 0x64),
    ink: (255, 255, 255),
    scrim_rgb: (0, 0, 0),
};

pub(crate) static LIGHT_T: Theme = Theme {
    bg: (0xF6, 0xF7, 0xFB),
    side: (0xFF, 0xFF, 0xFF),
    panel: (0xFF, 0xFF, 0xFF),
    panel2: (0xF2, 0xF3, 0xF8),
    hover_a: argb(13, 20, 22, 32),
    active_a: argb(23, 20, 22, 32),
    line_a: argb(20, 20, 22, 32),
    line2_a: argb(38, 20, 22, 32),
    t1: (0x14, 0x16, 0x1D),
    t2: (0x5B, 0x60, 0x72),
    t3: (0x9D, 0xA2, 0xB2),
    accent: (0x7C, 0x5C, 0xFF),
    accent2: (0x3E, 0xC8, 0xC4),
    accent_soft: argb(36, 0x7C, 0x5C, 0xFF),
    on_accent: (0xFF, 0xFF, 0xFF),
    shadow_rgb: (0, 0, 0),
    shadow_a: 22,
    scrim: 184,
    close_hover: (0xE0, 0x48, 0x3C),
    chip_a: 8,

    scroll: (0xD1, 0xD5, 0xDB),
    scroll_hot: (0x9C, 0xA3, 0xAF),
    ink: (0, 0, 0),
    scrim_rgb: (255, 255, 255),
};

pub(crate) static DARK_MODE: AtomicBool = AtomicBool::new(true);
/// 强调色索引：0 星云紫（默认）/ 1 青 / 2 蓝 / 3 橙 / 4 粉
pub(crate) static ACCENT_IDX: AtomicU8 = AtomicU8::new(0);
/// 主色 + 副色（渐变第二端）
pub(crate) type AccentPair = ((u8, u8, u8), (u8, u8, u8));
pub(crate) const ACCENTS: [AccentPair; 5] = [
    ((0x7C, 0x5C, 0xFF), (0x3E, 0xC8, 0xC4)),
    ((0x3E, 0xC8, 0xC4), (0x7C, 0x5C, 0xFF)),
    ((0x5B, 0x8D, 0xEF), (0x5C, 0xC8, 0xE8)),
    ((0xE0, 0x79, 0x4E), (0xE8, 0xA2, 0x5C)),
    ((0xE3, 0x6F, 0xA8), (0xA5, 0x6B, 0xFF)),
];

/// 歌单 5 色主题色（与原型 `playlistToneList()` 一致），新建时按数量循环。
pub(crate) const PLAYLIST_TONES: [(u8, u8, u8); 5] = [
    (0xA8, 0xCB, 0xD7),
    (0xAF, 0xC4, 0x90),
    (0xDF, 0xB3, 0x91),
    (0xC2, 0xAE, 0xCD),
    (0xD9, 0xC9, 0x86),
];

pub(crate) fn playlist_tone(i: u8) -> (u8, u8, u8) {
    PLAYLIST_TONES[(i as usize) % PLAYLIST_TONES.len()]
}

pub(crate) fn g_playlist_tone(i: u8) -> u32 {
    ga(255, playlist_tone(i))
}

/// 当前调色板。按值返回，调用方照常用 `th().xxx`。
pub(crate) fn th() -> Theme {
    let mut t = if DARK_MODE.load(Ordering::Relaxed) { DARK_T } else { LIGHT_T };
    let idx = (ACCENT_IDX.load(Ordering::Relaxed) as usize).min(ACCENTS.len() - 1);
    if idx > 0 {
        let (a, b) = ACCENTS[idx];
        t.accent = a;
        t.accent2 = b;
        t.accent_soft = argb(36, a.0, a.1, a.2);
    }
    t
}

/// 两色混合（GDI 文字无 alpha，淡色只能混进底色）。
pub(crate) fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

pub(crate) fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub(crate) fn set_dark(v: bool) {
    DARK_MODE.store(v, Ordering::Relaxed);
}

pub(crate) fn set_accent(i: u8) {
    ACCENT_IDX.store(i.min((ACCENTS.len() - 1) as u8), Ordering::Relaxed);
}

/// 封面占位渐变：与设计稿的 8 组线性渐变一一对应。
pub(crate) const COVER_GRADS: [AccentPair; 8] = [
    ((0xE0, 0x79, 0x4E), (0x74, 0x2A, 0x18)),
    ((0x5C, 0x7F, 0xA8), (0x1C, 0x2C, 0x3E)),
    ((0x7B, 0x5F, 0xC4), (0x2A, 0x1E, 0x4A)),
    ((0x4F, 0xAE, 0x9C), (0x17, 0x3D, 0x3A)),
    ((0xC0, 0xA2, 0x67), (0x46, 0x3B, 0x22)),
    ((0xB4, 0x5E, 0x85), (0x3F, 0x1D, 0x33)),
    ((0x6A, 0x8F, 0xD6), (0x1E, 0x2B, 0x4C)),
    ((0x8C, 0x8F, 0xA8), (0x2C, 0x2F, 0x3D)),
];

/// 取第 `i` 组封面占位渐变的两个 GDI+ 颜色（ARGB）。
pub(crate) fn cover_grad(i: usize) -> (u32, u32) {
    let (a, b) = COVER_GRADS[i % COVER_GRADS.len()];
    (ga(255, a), ga(255, b))
}

/// GDI COLORREF (0x00BBGGRR).
pub(crate) fn rgb(c: (u8, u8, u8)) -> u32 {
    ((c.2 as u32) << 16) | ((c.1 as u32) << 8) | c.0 as u32
}

/// GDI+ ARGB.
pub(crate) fn ga(a: u8, c: (u8, u8, u8)) -> u32 {
    argb(a, c.0, c.1, c.2)
}

// ---- GDI+ 填充 / 描边出口（ARGB） ---------------------------------------------

pub(crate) fn g_side() -> u32 { ga(255, th().side) }
/// 整窗主区底色（设置页主区等）
pub(crate) fn g_bg() -> u32 { ga(255, th().bg) }
/// 面板底：卡片、底栏、搜索框、队列弹窗全部用它，不再区分 `g_menu`。
pub(crate) fn g_panel() -> u32 { ga(255, th().panel) }
pub(crate) fn g_panel2() -> u32 { ga(255, th().panel2) }
pub(crate) fn g_text() -> u32 { ga(255, th().t1) }
pub(crate) fn g_text2() -> u32 { ga(255, th().t2) }
pub(crate) fn g_mute() -> u32 { ga(255, th().t3) }
pub(crate) fn g_accent() -> u32 { ga(255, th().accent) }
pub(crate) fn g_accent2() -> u32 { ga(255, th().accent2) }
pub(crate) fn g_on_accent() -> u32 { ga(255, th().on_accent) }
pub(crate) fn g_line() -> u32 { th().line_a }
pub(crate) fn g_line2() -> u32 { th().line2_a }
pub(crate) fn g_hover_bg() -> u32 { th().hover_a }
pub(crate) fn g_sel_bg() -> u32 { th().active_a }

// ---- GDI 文字色出口（COLORREF） ----------------------------------------------

/// 整窗底色（COLORREF）：窗口擦背景、沉浸页铺底用。
pub(crate) fn c_bg() -> u32 { rgb(th().bg) }

pub(crate) fn c_text() -> u32 { rgb(th().t1) }

pub(crate) fn c_text2() -> u32 { rgb(th().t2) }

pub(crate) fn c_mute() -> u32 { rgb(th().t3) }

/// GDI 文字用的强调色（COLORREF）。图标必须用 `g_accent()`（GDI+ ARGB）。
pub(crate) fn c_accent() -> u32 { rgb(th().accent) }

/// GDI 文字用的主色上的前景（COLORREF）。
pub(crate) fn c_on_accent() -> u32 { rgb(th().on_accent) }

/// 渐变底（首页 Hero / 详情 Banner）上的主文字（COLORREF）。
///
/// **必须**用 COLORREF：这两处底色是渐变，文字只能纯白。
/// 传 `ga(255, (255,255,255))` 会被 `SetTextColor` 当成 `0xFFFFFF` BGR → 渲染成纯黑。
pub(crate) fn c_on_grad() -> u32 { rgb((255, 255, 255)) }

/// 渐变底上的次级文字（COLORREF）：白按 `keep` 比例与渐变色预混。
///
/// 设计稿用 `opacity:.82/.85`；GDI 文字没有 alpha，只能把白混进底色。
/// 渐变中段取 `blend(accent, accent2, .5)`，与 Hero/Banner 的实际中间色一致。
pub(crate) fn c_on_grad_soft(keep: f32) -> u32 {
    let t = th();
    let mid = blend(t.accent, t.accent2, 0.5);
    rgb(blend(mid, (255, 255, 255), keep))
}


/// translucent ink overlay (hover / pressed / dividers)
pub(crate) fn hov(a: u8) -> u32 {
    let ink = th().ink;
    argb(a, ink.0, ink.1, ink.2)
}

/// 通用控件底盘的唯一出口。
pub(crate) fn control_fill(hover: bool, press: bool) -> u32 {
    if press { th().active_a } else if hover { th().hover_a } else { 0 }
}

/// 关闭键专用红色（悬停 / 按下）。
pub(crate) fn close_fill(hover: bool, press: bool) -> u32 {
    if press || hover { ga(255, th().close_hover) } else { 0 }
}

pub(crate) fn shadow_col() -> u32 {
    argb(th().shadow_a, th().shadow_rgb.0, th().shadow_rgb.1, th().shadow_rgb.2)
}

/// 把带 alpha 的叠加色合成到不透明底色上，返回 ARGB（alpha=255）。
/// 封面遮罩环需要与所在行/卡片的实际底色完全一致，才能把锯齿边缘“盖干净”。
pub(crate) fn compose(base: (u8, u8, u8), over: u32) -> u32 {
    let a = (over >> 24) & 0xFF;
    if a == 0 {
        return ga(255, base);
    }
    let mix = |c: u8, o: u32| -> u8 {
        ((c as u32 * (255 - a) + o * a + 127) / 255) as u8
    };
    let r = mix(base.0, (over >> 16) & 0xFF);
    let g = mix(base.1, (over >> 8) & 0xFF);
    let b = mix(base.2, over & 0xFF);
    argb(255, r, g, b)
}

/// 列表行 / 卡片在悬停、选中后的实际表面色（用于封面遮罩环）。
pub(crate) fn g_row_surface(hover: bool, picked: bool, held: bool) -> u32 {
    let over = if held || picked {
        th().active_a
    } else if hover {
        th().hover_a
    } else {
        0
    };
    compose(th().bg, over)
}

/// 面板内部行（队列小窗）的表面色。
pub(crate) fn g_panel_surface(hover: bool, picked: bool, held: bool) -> u32 {
    let over = if held || picked {
        th().active_a
    } else if hover {
        th().hover_a
    } else {
        0
    };
    compose(th().panel, over)
}

/// 搜索框胶囊与原生 EDIT 必须共用同一个填充色，否则控件边缘会露出接缝。
pub(crate) fn search_bg() -> (u8, u8, u8) {
    th().panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theming_is_consistent() {
        assert_ne!(DARK_T.bg, LIGHT_T.bg);
        assert_ne!(DARK_T.t1, LIGHT_T.t1);
        // 强调色在两种主题下都应可辨认
        assert!(DARK_T.accent.0 as u16 + DARK_T.accent.1 as u16 + DARK_T.accent.2 as u16 > 300);
    }
}
