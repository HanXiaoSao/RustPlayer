//! 调色板与颜色换算（含搜索框底色）。
use std::sync::atomic::{AtomicBool, Ordering};

// ARGB packer for GDI+ (alpha first).
pub(crate) fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

// ---------------------------------------------------------------------------
// Theme - every colour and alpha the UI uses lives here, so the light/dark
// switch is just one atomic read away.
// ---------------------------------------------------------------------------
pub(crate) struct Theme {
    pub(crate) page: (u8, u8, u8),
    pub(crate) side: (u8, u8, u8),
    pub(crate) bar: (u8, u8, u8),
    pub(crate) menu: (u8, u8, u8),
    pub(crate) text: (u8, u8, u8),
    pub(crate) text2: (u8, u8, u8),
    pub(crate) dim: (u8, u8, u8),
    pub(crate) mute: (u8, u8, u8),
    pub(crate) faint: (u8, u8, u8),
    pub(crate) accent: (u8, u8, u8),
    pub(crate) on_accent: (u8, u8, u8),
    /// translucent overlay colour: white on dark, black on light
    pub(crate) ink: (u8, u8, u8),
    /// scrim painted over the blurred artwork: black in dark mode so white text
    /// reads, white in light mode so the dark text does
    pub(crate) scrim_rgb: (u8, u8, u8),
    pub(crate) shadow_rgb: (u8, u8, u8),
    pub(crate) shadow_a: u8,
    pub(crate) hover_a: u8,
    pub(crate) sel_a: u8,
    pub(crate) chip_a: u8,
    pub(crate) cover_ph: u8,
    pub(crate) scrim: u8,
}

pub(crate) static DARK_T: Theme = Theme {
    page: (0x10, 0x10, 0x12),
    side: (0x17, 0x17, 0x1B),
    bar: (0x1C, 0x1C, 0x21),
    menu: (0x25, 0x25, 0x2C),
    text: (0xF2, 0xF2, 0xF5),
    text2: (0xD6, 0xD6, 0xDC),
    dim: (0x9A, 0x9A, 0xA4),
    mute: (0x6A, 0x6A, 0x74),
    faint: (0x52, 0x52, 0x5C),
    accent: (0xFF, 0xB8, 0x6B),
    on_accent: (0x1A, 0x14, 0x0C),
    ink: (255, 255, 255),
    scrim_rgb: (0, 0, 0),
    shadow_rgb: (0, 0, 0),
    shadow_a: 26,
    hover_a: 12,
    sel_a: 18,
    chip_a: 12,
    cover_ph: 14,
    scrim: 122,
};

pub(crate) static LIGHT_T: Theme = Theme {
    page: (0xF5, 0xF3, 0xF0),
    side: (0xFC, 0xFB, 0xF9),
    bar: (0xFF, 0xFF, 0xFF),
    menu: (0xFF, 0xFF, 0xFF),
    text: (0x1D, 0x1C, 0x1B),
    text2: (0x33, 0x31, 0x2F),
    // 浅色底上的次级文字要压得更深：灰度抗锯齿换成 ClearType 后，这两档是
    // 「清不清晰」的分水岭
    dim: (0x59, 0x55, 0x50),
    mute: (0x6A, 0x63, 0x5C),
    faint: (0x7E, 0x77, 0x6E),
    accent: (0xE0, 0x7A, 0x3C),
    on_accent: (0xFF, 0xFF, 0xFF),
    ink: (0, 0, 0),
    scrim_rgb: (255, 255, 255),
    shadow_rgb: (0, 0, 0),
    shadow_a: 18,
    hover_a: 10,
    sel_a: 11,
    chip_a: 8,
    cover_ph: 9,
    scrim: 182,
};

pub(crate) static DARK_MODE: AtomicBool = AtomicBool::new(true);

pub(crate) fn th() -> &'static Theme {
    if DARK_MODE.load(Ordering::Relaxed) { &DARK_T } else { &LIGHT_T }
}

/// GDI text carries no alpha, so "faded" has to mean blended into the page.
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

/// GDI COLORREF (0x00BBGGRR).
pub(crate) fn rgb(c: (u8, u8, u8)) -> u32 {
    ((c.2 as u32) << 16) | ((c.1 as u32) << 8) | c.0 as u32
}

/// GDI+ ARGB.
pub(crate) fn ga(a: u8, c: (u8, u8, u8)) -> u32 {
    argb(a, c.0, c.1, c.2)
}

// short accessors used all over the painters
pub(crate) fn c_page() -> u32 { rgb(th().page) }

pub(crate) fn c_text() -> u32 { rgb(th().text) }

pub(crate) fn c_text2() -> u32 { rgb(th().text2) }

pub(crate) fn c_dim() -> u32 { rgb(th().dim) }

pub(crate) fn c_mute() -> u32 { rgb(th().mute) }

pub(crate) fn c_faint() -> u32 { rgb(th().faint) }

pub(crate) fn c_accent() -> u32 { rgb(th().accent) }

pub(crate) fn g_text() -> u32 { ga(255, th().text) }

pub(crate) fn g_dim() -> u32 { ga(255, th().dim) }

pub(crate) fn g_mute() -> u32 { ga(255, th().mute) }

pub(crate) fn g_accent() -> u32 { ga(255, th().accent) }

pub(crate) fn g_side() -> u32 { ga(255, th().side) }

pub(crate) fn g_bar() -> u32 { ga(255, th().bar) }

/// translucent ink overlay (hover / pressed / dividers)
pub(crate) fn hov(a: u8) -> u32 { argb(a, th().ink.0, th().ink.1, th().ink.2) }

/// 通用控件底盘的唯一出口：**静息无底、悬停 20、按下 30**。
/// 播放/暂停那组传输键是例外，保留原来的层次，不走这里。
pub(crate) fn control_fill(hover: bool, press: bool) -> u32 {
    hov(if press { 30 } else if hover { 20 } else { 0 })
}

/// 关闭键专用红色三档（淡红 → 悬停红 → 按下深红），形状仍走通用底盘。
pub(crate) fn close_fill(hover: bool, press: bool) -> u32 {
    if press { argb(255, 0xA3, 0x22, 0x16) }
    else if hover { argb(255, 0xC4, 0x2B, 0x1C) }
    else { 0 }
}

pub(crate) fn shadow_col() -> u32 { argb(th().shadow_a, th().shadow_rgb.0, th().shadow_rgb.1, th().shadow_rgb.2) }

/// The capsule and the EDIT must share one fill colour or a seam shows where the
/// control sits inside the drawn box.
pub(crate) fn search_bg() -> (u8, u8, u8) {
    blend(th().page, th().ink, 0.05)
}
