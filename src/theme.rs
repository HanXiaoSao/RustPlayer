//! 调色板与颜色换算（含搜索框底色）。
use std::sync::atomic::{AtomicBool, Ordering};

// ARGB packer for GDI+ (alpha first).
pub(crate) fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

// ---------------------------------------------------------------------------
// 设计标尺（Design tokens）
//
// Apple HIG 的核心不是某个具体颜色，而是**成体系的数值**：间距吃 4/8 网格、
// 字号有明确阶梯、圆角只有几档、字重只用 400/500/600/700。绘制代码里出现
// 裸字面量（比如 `, 9, 400` 或 `12.0` 圆角）就会慢慢跑偏，所以统一收在这里。
//
// 规则：新的绘制代码一律引用这些常量；修改视觉只改这里。
// ---------------------------------------------------------------------------

pub(crate) mod scale {
    /// 圆角：控件 / 列表底色统一 8（更大的圆角都由「高度的一半」推导）。
    pub(crate) const R_MD: f32 = 8.0;

    /// 字号阶梯：下限 11（小于 11 在 ClearType 下会发虚）。
    pub(crate) const F_XS: i32 = 11;
    pub(crate) const F_SM: i32 = 12;
    pub(crate) const F_MD: i32 = 13;

    /// 字重：Apple 用 Medium(500) 最多，标题才上 600/700。
    pub(crate) const W_REG: i32 = 400;
    pub(crate) const W_MED: i32 = 500;
    pub(crate) const W_SEMI: i32 = 600;
    pub(crate) const W_BOLD: i32 = 700;
}

// ---------------------------------------------------------------------------
// Theme - every colour and alpha the UI uses lives here, so the light/dark
// switch is just one atomic read away.
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
pub(crate) struct Theme {
    pub(crate) page: (u8, u8, u8),
    /// 弹层 / 对话框表面（列表与底栏已不再使用独立底色）
    pub(crate) bar: (u8, u8, u8),
    pub(crate) menu: (u8, u8, u8),
    /// 列表悬停底 / 侧栏选中块 / 1px 分割线（扁平化后由这三个角色承担层级）
    pub(crate) hover_bg: (u8, u8, u8),
    pub(crate) sel_bg: (u8, u8, u8),
    pub(crate) line: (u8, u8, u8),
    /// 空态 / 占位块的淡底强度
    pub(crate) chip_a: u8,
    pub(crate) cover_ph: u8,
    /// 滚动条：默认 / 悬停
    pub(crate) scroll: (u8, u8, u8),
    pub(crate) scroll_hot: (u8, u8, u8),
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
    pub(crate) scrim: u8,
}

pub(crate) static DARK_T: Theme = Theme {
    page: (0x10, 0x10, 0x12),
    bar: (0x1C, 0x1C, 0x21),
    menu: (0x25, 0x25, 0x2C),
    hover_bg: (0x1A, 0x1A, 0x1E),
    sel_bg: (0x24, 0x24, 0x29),
    line: (0x28, 0x28, 0x2E),
    scroll: (0x3A, 0x3A, 0x42),
    scroll_hot: (0x5A, 0x5A, 0x64),
    chip_a: 12,
    cover_ph: 14,
    text: (0xF2, 0xF2, 0xF5),
    text2: (0xD6, 0xD6, 0xDC),
    dim: (0x9A, 0x9A, 0xA4),
    mute: (0x6A, 0x6A, 0x74),
    faint: (0x52, 0x52, 0x5C),
    // 珊瑚红：比 Apple 的 #FA2D48 柔一档，在冷调深灰底上不刺眼
    accent: (0xFF, 0x5C, 0x72),
    on_accent: (0x1A, 0x0C, 0x10),
    ink: (255, 255, 255),
    scrim_rgb: (0, 0, 0),
    shadow_rgb: (0, 0, 0),
    shadow_a: 26,
    scrim: 122,
};

pub(crate) static LIGHT_T: Theme = Theme {
    page: (0xF5, 0xF6, 0xF8),
    bar: (0xFF, 0xFF, 0xFF),
    menu: (0xFF, 0xFF, 0xFF),
    hover_bg: (0xF3, 0xF4, 0xF6),
    sel_bg: (0xEB, 0xEC, 0xEF),
    line: (0xE5, 0xE7, 0xEB),
    scroll: (0xD1, 0xD5, 0xDB),
    scroll_hot: (0x9C, 0xA3, 0xAF),
    chip_a: 8,
    cover_ph: 9,
    text: (0x11, 0x18, 0x27),
    text2: (0x1F, 0x29, 0x37),
    dim: (0x4B, 0x55, 0x63),
    mute: (0x6B, 0x72, 0x80),
    faint: (0x9C, 0xA3, 0xAF),
    // 浅色底上直接用 Apple Music 的品红：对比度足够，也不发灰
    accent: (0xE8, 0x3B, 0x50),
    on_accent: (0xFF, 0xFF, 0xFF),
    ink: (0, 0, 0),
    scrim_rgb: (255, 255, 255),
    shadow_rgb: (0, 0, 0),
    shadow_a: 18,
    scrim: 182,
};

pub(crate) static DARK_MODE: AtomicBool = AtomicBool::new(true);

// ---------------------------------------------------------------------------
// 配色方案（Scheme）—— 铃音 / 椒盐 那种"换个主题换整套配色"的做法。
//
// 一个方案 = 主色与深/浅模式各自的整套背景色调。文字继续按深浅模式
// 保持可读；面板、选中态与控件统一由当前方案合成。
// ---------------------------------------------------------------------------

pub(crate) struct Scheme {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    /// 深色模式主色
    pub(crate) accent_dark: (u8, u8, u8),
    /// 浅色模式主色
    pub(crate) accent_light: (u8, u8, u8),
}

pub(crate) static SCHEMES: [Scheme; 6] = [
    Scheme { id: "coral",  name: "烈焰",   accent_dark: (0xFF, 0x5C, 0x72), accent_light: (0xE8, 0x3B, 0x50) },
    Scheme { id: "linden", name: "椒盐",   accent_dark: (0xB8, 0xD3, 0x4A), accent_light: (0x86, 0xA8, 0x1E) },
    Scheme { id: "mint",   name: "铃音",   accent_dark: (0x35, 0xC7, 0xA8), accent_light: (0x14, 0x9C, 0x82) },
    Scheme { id: "lilac",  name: "紫罗兰", accent_dark: (0xA7, 0x8B, 0xFA), accent_light: (0x7A, 0x5A, 0xE0) },
    Scheme { id: "cobalt", name: "靛蓝",   accent_dark: (0x4C, 0x8D, 0xFF), accent_light: (0x2C, 0x6C, 0xE0) },
    Scheme { id: "sakura", name: "樱粉",   accent_dark: (0xFF, 0x7A, 0xA8), accent_light: (0xE0, 0x4F, 0x86) },
];

static SCHEME_IDX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 当前配色方案。索引写进配置，重启后还原。
pub(crate) fn scheme() -> &'static Scheme {
    let i = SCHEME_IDX.load(Ordering::Relaxed);
    &SCHEMES[i.min(SCHEMES.len() - 1)]
}

pub(crate) fn scheme_index() -> usize {
    SCHEME_IDX.load(Ordering::Relaxed).min(SCHEMES.len() - 1)
}

pub(crate) fn set_scheme(i: usize) {
    SCHEME_IDX.store(i.min(SCHEMES.len() - 1), Ordering::Relaxed);
}

/// 按 id 还原（配置里存的是 id，方案顺序变了也不会指错）。
pub(crate) fn set_scheme_by_id(id: &str) {
    if let Some(i) = SCHEMES.iter().position(|s| s.id == id) {
        set_scheme(i);
    }
}

/// 当前调色板。**按值返回**：强调色与面板颜色来自配色方案，
/// 所以每次取都要合成一份副本（几十字节，可忽略）。
pub(crate) fn th() -> Theme {
    let dark = DARK_MODE.load(Ordering::Relaxed);
    compose_theme(if dark { DARK_T } else { LIGHT_T }, dark, scheme())
}

fn compose_theme(mut t: Theme, dark: bool, s: &Scheme) -> Theme {
    t.accent = if dark { s.accent_dark } else { s.accent_light };
    // 主色亮就用深字、暗就用白字：不同方案的主色明度差很多，写死会翻车
    let lum = 0.299 * t.accent.0 as f32 + 0.587 * t.accent.1 as f32 + 0.114 * t.accent.2 as f32;
    t.on_accent = if lum > 150.0 { (0x1A, 0x1A, 0x1E) } else { (0xFF, 0xFF, 0xFF) };
    // 扁平化：页面/列表/底栏统一中性底色，方案只负责主色与强调。
    // 选中块、悬停底、分割线是独立角色，不参与换肤——换肤只换一个按钮色，
    // 不再把整窗染成另一套灰。
    t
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

pub(crate) fn g_bar() -> u32 { ga(255, th().bar) }

pub(crate) fn c_line() -> u32 { rgb(th().line) }

pub(crate) fn g_line() -> u32 { ga(255, th().line) }

/// 列表悬停底 / 侧栏选中块（扁平化的唯一两级底色）
pub(crate) fn g_hover_bg() -> u32 { ga(255, th().hover_bg) }

pub(crate) fn g_sel_bg() -> u32 { ga(255, th().sel_bg) }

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

/// 搜索框胶囊与原生 EDIT 必须共用同一个填充色，否则控件边缘会露出接缝。
/// 扁平化后是白底（深色是抬高一档的面板色），描边另画。
pub(crate) fn search_bg() -> (u8, u8, u8) {
    th().bar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_changes_surface_palette_in_both_color_modes() {
        let coral = &SCHEMES[0];
        let mint = &SCHEMES[2];
        let dark_coral = compose_theme(DARK_T, true, coral);
        let dark_mint = compose_theme(DARK_T, true, mint);
        let light_coral = compose_theme(LIGHT_T, false, coral);
        let light_mint = compose_theme(LIGHT_T, false, mint);
        // 扁平化后表面是中性色：方案只换主色，不换整窗灰
        assert_eq!(light_coral.page, light_mint.page);
        assert_eq!(light_coral.line, light_mint.line);
        assert_ne!(dark_coral.accent, dark_mint.accent);
        assert_ne!(light_coral.accent, light_mint.accent);
        // 主色上的字色随明度自动选，不许写死（椒盐的深/浅两档对比最明显）
        let dark_linden = compose_theme(DARK_T, true, &SCHEMES[1]);
        let light_linden = compose_theme(LIGHT_T, false, &SCHEMES[1]);
        assert_ne!(dark_linden.on_accent, light_linden.on_accent);
    }
}
