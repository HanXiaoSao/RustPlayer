//! GDI / GDI+ 绘制原语、文本与字形。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, RECT, SIZE};
use winapi::um::wingdi::{CreateFontW, CreateSolidBrush, GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextColor, TextOutW, SaveDC, RestoreDC, IntersectClipRect};
use winapi::um::winuser::{DrawTextW, FillRect, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER};

// ---------------------------------------------------------------------------
// GDI+ flat API
// ---------------------------------------------------------------------------
#[repr(C)]
pub(crate) struct GpStartupInput {
    pub(crate) version: u32,
    pub(crate) debug_event_callback: *mut c_void,
    pub(crate) suppress_background_thread: i32,
    pub(crate) suppress_external_codecs: i32,
}

#[link(name = "gdiplus")]
extern "system" {
    pub(crate) fn GdiplusStartup(token: *mut usize, input: *const GpStartupInput, output: *mut c_void) -> i32;
    pub(crate) fn GdiplusShutdown(token: usize);
    pub(crate) fn GdipCreateFromHDC(hdc: HDC, g: *mut *mut c_void) -> i32;
    pub(crate) fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    /// 把 GDI+ 的批处理命令立刻落到 DC 上。GDI+ 与 GDI 混用同一个 HDC 时**必须**在
    /// 画 GDI 文字之前调用，否则后画的 `TextOutW` 会被稍后才真正执行的填充覆盖掉。
    pub(crate) fn GdipFlush(g: *mut c_void, options: i32) -> i32;
    pub(crate) fn GdipSetSmoothingMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipSetPixelOffsetMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
pub(crate) fn GdipCreateLineBrushFromRect(rect: *const f32, c1: u32, c2: u32,
                                          mode: i32, wrap: i32, brush: *mut *mut c_void) -> i32;
pub(crate) fn GdipFillRectangleI(g: *mut c_void, brush: *mut c_void,
    x: i32, y: i32, w: i32, h: i32) -> i32;
pub(crate) fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    pub(crate) fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    pub(crate) fn GdipSetPenLineCap197819(pen: *mut c_void, start: i32, end: i32, dash: i32) -> i32;
    pub(crate) fn GdipSetPenLineJoin(pen: *mut c_void, join: i32) -> i32;
    pub(crate) fn GdipDeletePen(pen: *mut c_void) -> i32;
    pub(crate) fn GdipCreatePath(mode: i32, path: *mut *mut c_void) -> i32;
    pub(crate) fn GdipAddPathArc(path: *mut c_void, x: f32, y: f32, w: f32, h: f32,
                      start: f32, sweep: f32) -> i32;
    pub(crate) fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub(crate) fn GdipClosePathFigure(path: *mut c_void) -> i32;
    pub(crate) fn GdipFillPath(g: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    pub(crate) fn GdipDeletePath(path: *mut c_void) -> i32;
    pub(crate) fn GdipDrawLine(g: *mut c_void, pen: *mut c_void,
                    x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub(crate) fn GdipSetClipRect(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, combine: i32) -> i32;
    pub(crate) fn GdipSetClipPath(g: *mut c_void, path: *mut c_void, combine: i32) -> i32;
    pub(crate) fn GdipResetClip(g: *mut c_void) -> i32;
    pub(crate) fn GdipSaveGraphics(g: *mut c_void, state: *mut u32) -> i32;
    pub(crate) fn GdipRestoreGraphics(g: *mut c_void, state: u32) -> i32;
    // procedural texture
    pub(crate) fn GdipDisposeImage(image: *mut c_void) -> i32;
    pub(crate) fn GdipDrawImageRectRect(g: *mut c_void, image: *mut c_void,
                             dx: f32, dy: f32, dw: f32, dh: f32,
                             sx: f32, sy: f32, sw: f32, sh: f32,
                             src_unit: i32, attrs: *mut c_void,
                             callback: *mut c_void, data: *mut c_void) -> i32;
    // Stage 5: alpha text, clipping, flat background
    pub(crate) fn GdipAddPathEllipse(path: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    pub(crate) fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> i32;
    pub(crate) fn GdipDrawPath(g: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    pub(crate) fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32,
                                 scan0: *mut u8, bitmap: *mut *mut c_void) -> i32;
    // 纹理画刷：用「填充」代替「裁剪」来画圆角封面。
    // GDI+ 的 SetClipPath 是硬裁剪，不抗锯齿，圆角永远带齿；
    // 而 FillPath 走 SmoothingMode，填充出来的圆角边缘才是真正平滑的。
    // 带目标矩形的重载 = 把整张图缩放映射到 (x,y,w,h)，缩放质量跟 InterpolationMode 走。
    pub(crate) fn GdipCreateTexture2(image: *mut c_void, wrap: i32,
                                     x: f32, y: f32, w: f32, h: f32,
                                     brush: *mut *mut c_void) -> i32;
}

/// 全项目图标统一描边笔：Apple Music / SF Symbols 风格，圆头圆角。
/// SF Symbols 描边相对宽度约 0.083（1024 系），小尺寸至少 1.7px 保证清晰。
pub(crate) unsafe fn icon_pen(color: u32, s: f32) -> *mut c_void {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, (s * 0.22).max(1.7), 2, &mut pen) != 0 || pen.is_null() {
        return ptr::null_mut();
    }
    GdipSetPenLineCap197819(pen, 2, 2, 2); // LineCapRound
    GdipSetPenLineJoin(pen, 2);             // LineJoinRound
    pen
}

/// 新图标集（统一细描边、空心几何）专用笔：描边宽度 ≈ 0.10s（参考图 100px 框 / 9px 线），
/// 小尺寸下限 1.4px。只用于把原先的实心字形改成描边，不影响既有描边图标的线宽。
pub(crate) unsafe fn icon_pen_line(color: u32, s: f32) -> *mut c_void {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, (s * 0.10).max(1.4), 2, &mut pen) != 0 || pen.is_null() {
        return ptr::null_mut();
    }
    GdipSetPenLineCap197819(pen, 2, 2, 2);
    GdipSetPenLineJoin(pen, 2);
    pen
}

pub(crate) unsafe fn rounded_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let rr = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let d = rr * 2.0;
    if d <= 0.0 {
        GdipAddPathLine(p, x, y, x + w, y);
        GdipAddPathLine(p, x + w, y, x + w, y + h);
        GdipAddPathLine(p, x + w, y + h, x, y + h);
    } else {
        GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    }
    GdipClosePathFigure(p);
    p
}

// ---------------------------------------------------------------------------
// Drawing primitives
// ---------------------------------------------------------------------------

thread_local! {
    /// 当前帧的 GDI+ Graphics（由 paint 入口绑定），供"画文字前先 flush"使用。
    static CUR_G: Cell<*mut c_void> = Cell::new(ptr::null_mut());
}

pub(crate) fn bind_g(g: *mut c_void) { CUR_G.with(|c| c.set(g)); }

/// 淡入蒙版（§2.3.3 统一动效）。
///
/// GDI+ 里逐个图元加 alpha 很麻烦，这里换了个思路：弹层照常画完，
/// 再用**底色**蒙版盖住它，alpha 随动画推进从 150 降到 0 —— 视觉上就是
/// 弹层从背景里淡入。零额外依赖、一次填充。
pub(crate) unsafe fn fade_overlay(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, p: f32) {
    if p >= 1.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    // 峰值只到 70（约 27% 不透明）：太高会变成"闪一下"，太低又没过渡感
    let a = ((1.0 - p) * 70.0) as u8;
    if a == 0 {
        return;
    }
    fill_round(g, x, y, w, h, 0.0, crate::theme::ga(a, crate::theme::th().page));
}

thread_local! {
    /// GDI+ 实心画刷按颜色缓存。一屏几百个圆角矩形，以前每次都是 Create + Delete
    /// 一支画刷；颜色种类有限（主题色 + 几档叠层 alpha），缓存后稳态零创建。
    /// 进程退出不回收 —— 与字体缓存同一取舍，数量有界。
    static GP_BRUSH: RefCell<HashMap<u32, *mut c_void>> = RefCell::new(HashMap::new());
    /// GDI 实心画刷同理：页面底色、表头带每帧各一次。
    static GDI_BRUSH: RefCell<HashMap<u32, usize>> = RefCell::new(HashMap::new());

    /// 渐变画刷：整窗背景 + 三处表头底，每帧 4–5 次。
    /// key 是 `(上端色, 下端色, 渐变范围宽高)` —— 背景色只在切歌/换主题时变，
    /// 稳态下每次都命中，等于零分配。
    static GP_GRAD: RefCell<HashMap<(u32, u32, u32, u32), *mut c_void>> = RefCell::new(HashMap::new());
    }

/// 取一支缓存的 GDI+ 实心画刷（**不要 Delete**：它归缓存所有）。
pub(crate) unsafe fn solid_fill(color: u32) -> *mut c_void {
    GP_BRUSH.with(|c| {
        let mut m = c.borrow_mut();
        if let Some(&b) = m.get(&color) { return b; }
        let mut b: *mut c_void = ptr::null_mut();
        if GdipCreateSolidFill(color, &mut b) != 0 || b.is_null() { b = ptr::null_mut(); }
        m.insert(color, b);
        b
    })
}

/// 取一支缓存的 GDI 画刷（**不要 Delete**）。`FillRect` 用完即还，不持有。
pub(crate) unsafe fn gdi_brush(color: u32) -> usize {
    GDI_BRUSH.with(|c| {
        let mut m = c.borrow_mut();
        *m.entry(color).or_insert_with(|| CreateSolidBrush(color) as usize)
    })
}

/// 画 GDI 文字之前调用：把排队的 GDI+ 命令刷到 DC 上，避免文字被后执行的填充盖住。
///
/// 只在"文字"这一侧调用（每帧几十次），而不是每个圆角矩形都刷（每帧几百次）：
/// 前者保证层级正确，后者会把 GDI+ 的批处理打散、滚动掉帧。
pub(crate) unsafe fn flush_gp() {
    let g = CUR_G.with(|c| c.get());
    if !g.is_null() { GdipFlush(g, 0); }
}

/// 图标键底盘的唯一实现：`fill == 0` 表示静息态不画。
/// 尺寸与圆角由调用方给，但全项目统一用 32×32 / r8。
pub(crate) unsafe fn icon_slab(g: *mut c_void, cx: f32, cy: f32, size: f32, radius: f32, fill: u32) {
    if fill == 0 { return; }
    fill_round(g, cx - size * 0.5, cy - size * 0.5, size, size, radius, fill);
}

/// 用「全幅垂直渐变」填充一个局部矩形。
///
/// `fw/fh` 是渐变的完整作用范围（通常是整个窗口），`x/y/w/h` 是这次要涂的区域。
/// 局部重绘（`paint_panels`）必须走这里而不是纯色，否则那块会变成一个色块。
pub(crate) unsafe fn fill_grad_region(g: *mut c_void, fw: f32, fh: f32,
                                    c1: u32, c2: u32,
                                    x: f32, y: f32, w: f32, h: f32) {
    // 缓存命中率接近 100%：背景色只在切歌 / 换主题时变，
    // 绘制层每帧都要画 4–5 块（整窗 + 三处表头），不能每次都建刷子。
    let key = (c1, c2, fw as u32, fh as u32);
    let b = GP_GRAD.with(|c| {
        let mut m = c.borrow_mut();
        if let Some(&b) = m.get(&key) { return b; }
        let r: [f32; 4] = [0.0, 0.0, fw, fh];
        let mut b: *mut c_void = ptr::null_mut();
        // mode 1 = LinearGradientModeVertical：上浅下深，和 Lycia 一致
        if GdipCreateLineBrushFromRect(r.as_ptr(), c1, c2, 1, 0, &mut b) != 0 || b.is_null() {
            b = ptr::null_mut();
        }
        // 上限 8 组：切歌会不断产生新 key，不设上限就是慢性泄漏
        if m.len() >= 8 { m.clear(); }
        m.insert(key, b);
        b
    });
    if b.is_null() { return; }
    GdipFillRectangleI(g, b, x as i32, y as i32, w as i32 + 1, h as i32 + 1);
}
pub(crate) unsafe fn fill_round(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let b = solid_fill(color);
    if b.is_null() { return; }
    let p = rounded_path(x, y, w, h, r);
    GdipFillPath(g, b, p);
    GdipDeletePath(p);
}

/// 圆角矩形 + 垂直渐变。占位封面用：纯色块太扁，渐变加首字符才像“封面”。
/// 渐变范围就是目标矩形本身（封面不需要跟全窗背景对齐）。
pub(crate) unsafe fn fill_round_grad(g: *mut c_void, x: f32, y: f32, w: f32, h: f32,
                                     r: f32, c1: u32, c2: u32) {
    let p = rounded_path(x, y, w, h, r);
    if p.is_null() { return; }
    let area: [f32; 4] = [x, y, w, h];
    let mut b: *mut c_void = ptr::null_mut();
    // mode 1 = 垂直：上浅下深，和全窗背景同一个方向
    if GdipCreateLineBrushFromRect(area.as_ptr(), c1, c2, 1, 0, &mut b) == 0 && !b.is_null() {
        GdipSetSmoothingMode(g, 4);
        GdipFillPath(g, b, p);
        GdipDeleteBrush(b);
    }
    GdipDeletePath(p);
}

/// 没有内嵌封面的占位卡：名字哈希选一组冷调低饱和底色，中央画首字符。
/// 原来这里是一个灰色音符方块，一屏几十个重复的灰块是整页最“廉价”的来源。
/// 纯绘制、零缓存：不占内存，也不参与 `sync_covers` 的淘汰逻辑。
pub(crate) unsafe fn cover_placeholder(g: *mut c_void, hdc: HDC, x: f32, y: f32,
                                       size: f32, radius: f32, key: &str) {
    // 冷中性色系（与 §2.3.1 一致）：不抢 accent，深浅两套主题都压得住白字
    const PALETTE: [(u8, u8, u8); 8] = [
        (0x3E, 0x4A, 0x6B), (0x3D, 0x55, 0x52), (0x5A, 0x44, 0x63), (0x5C, 0x4A, 0x3A),
        (0x35, 0x4E, 0x63), (0x4A, 0x46, 0x6E), (0x54, 0x3D, 0x45), (0x3F, 0x52, 0x45),
    ];
    use crate::theme::{blend, ga, is_dark};
    let base = PALETTE[(fnv(key) as usize) % PALETTE.len()];
    let (c1, c2) = if is_dark() {
        (ga(255, blend(base, (255, 255, 255), 0.14)),
         ga(255, blend(base, (0, 0, 0), 0.24)))
    } else {
        (ga(255, blend(base, (255, 255, 255), 0.34)),
         ga(255, blend(base, (255, 255, 255), 0.10)))
    };
    fill_round_grad(g, x, y, size, size, radius, c1, c2);

    let Some(ch) = key.chars().find(|c| !c.is_whitespace()) else { return };
    let s = ch.to_uppercase().to_string();
    let fs = ((size * 0.40) as i32).max(9);
    let w = text_w(hdc, &s, fs, 600) as f32;
    text_center_y(hdc, &s, x + (size - w) * 0.5, y + size * 0.5,
                  ga(238, (255, 255, 255)), fs, 600);
}

// ---------------------------------------------------------------------------
// Text (GDI: one cached font per size/weight, ClearType off the DIB)
// ---------------------------------------------------------------------------
thread_local! {
    static FONTS: RefCell<HashMap<(i32, i32), usize>> = RefCell::new(HashMap::new());
}

pub(crate) unsafe fn font_for(size: i32, weight: i32) -> usize {
    FONTS.with(|m| {
        let mut m = m.borrow_mut();
        *m.entry((size, weight)).or_insert_with(|| {
            // "Microsoft YaHei UI" has real CJK glyphs; Segoe UI does not, so
            // every Chinese string fell back to a font-linked face at
            // ANTIALIASED quality - which reads as blurry on the light theme.
            // CLEARTYPE_QUALITY (5) keeps stems sharp at 11-13 px.
            let face: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();
            CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) as usize
        })
    })
}

pub(crate) unsafe fn text(hdc: HDC, s: &str, x: i32, y: i32, color: u32, size: i32, weight: i32) {
    // 空串直接返回：`Vec<u16>` 为空时 `as_ptr()` 是悬垂指针（0x2），
    // 而 GDI 的 `TextOutW` / `DrawTextW` 即便 cch=0 也会去碰这个指针 →
    // 进程在 USER32 里 0xC000041D 崩掉。曲目 artist 为空时正好会走到这里。
    if s.is_empty() { return; }
    let font = font_for(size, weight);
    if font == 0 { return; }
    flush_gp();   // GDI+ 的命令必须先落盘，否则文字会被填充盖住
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    SetBkMode(hdc, 1);
    let wide: Vec<u16> = s.encode_utf16().collect();
    TextOutW(hdc, x, y, wide.as_ptr(), wide.len() as i32);
    SelectObject(hdc, old);
}

pub(crate) unsafe fn text_w(hdc: HDC, s: &str, size: i32, weight: i32) -> i32 {
    // 同 `text`：空串的 `as_ptr()` 是悬垂指针，`GetTextExtentPoint32W` 会解引用到它
    if s.is_empty() { return 0; }
    let font = font_for(size, weight);
    if font == 0 { return 0; }
    let old = SelectObject(hdc, font as *mut c_void);
    let wide: Vec<u16> = s.encode_utf16().collect();
    let mut sz: SIZE = std::mem::zeroed();
    GetTextExtentPoint32W(hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
    SelectObject(hdc, old);
    sz.cx
}

pub(crate) unsafe fn text_right(hdc: HDC, s: &str, x_right: i32, y: i32, color: u32, size: i32, weight: i32) {
    let w = text_w(hdc, s, size, weight);
    text(hdc, s, x_right - w, y, color, size, weight);
}

/// 在 `cy` 为**视觉中心**的水平带上画一行文字。
///
/// 这里不再自己算基线。`TextOutW` 的 y 是字符单元格顶（默认 `TA_TOP`），不是基线；
/// 之前按"基线 = cy + 0.36·字号 / cy + 度量偏移"回推，整条链路都建立在一个错误前提上，
/// 结果就是字永远差几像素、怎么调都不齐。
/// 正确做法是交给 GDI：给一个以 `cy` 为中心的矩形，`DT_VCENTER | DT_SINGLELINE`
/// 会按字体真实的 tmHeight/tmAscent 把整行居中，与字号、字重、中英文混排都无关。
pub(crate) unsafe fn text_center_y(hdc: HDC, s: &str, x: f32, cy: f32,
                                   color: u32, size: i32, weight: i32) {
    // 同道文字：空串传给 `DrawTextW` 会崩在 USER32 里
    if s.is_empty() { return; }
    let font = font_for(size, weight);
    if font == 0 { return; }
    flush_gp();
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    SetBkMode(hdc, 1);
    let wide: Vec<u16> = s.encode_utf16().collect();
    // 矩形高度取 3×字号：一定大于 tmHeight，DT_VCENTER 才有富余把它居中
    let pad = size as f32 * 1.5;
    let mut r = RECT {
        left: x.round() as i32,
        top: (cy - pad).round() as i32,
        right: (x + 2000.0) as i32,
        bottom: (cy + pad).round() as i32,
    };
    DrawTextW(hdc, wide.as_ptr(), wide.len() as i32, &mut r,
              DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(hdc, old);
}

/// 右对齐 + 垂直居中，用于列表的时长/计数列
pub(crate) unsafe fn text_right_center_y(hdc: HDC, s: &str, x_right: f32, cy: f32,
                                         color: u32, size: i32, weight: i32) {
    let w = text_w(hdc, s, size, weight) as f32;
    text_center_y(hdc, s, x_right - w, cy, color, size, weight);
}

thread_local! {
    /// 文本量测缓存。`GetTextExtentPoint32W` 每次都要 `SelectObject` 切字体再走一遍
    /// GDI 度量；一屏十几行 × 三四列，滚动时每帧几百次，且同一串文字逐帧重复。
    /// 键用 64 位 FNV（不值得为缓存分配 String），值是该字号下的像素宽。
    static MEASURE: RefCell<HashMap<(u64, i32, i32), i32>> = RefCell::new(HashMap::new());
    /// 省略结果缓存：同一行同一宽度每帧都要重跑一遍二分，直接记住截断后的串。
    static ELLIPSIS: RefCell<HashMap<(u64, i32, i32, i32), String>> = RefCell::new(HashMap::new());
}

/// FNV-1a：给"文本 → 宽度"缓存做键，避免为了查表而 `to_string()`。
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub(crate) unsafe fn text_w_cached(hdc: HDC, s: &str, size: i32, weight: i32) -> i32 {
    let key = (fnv(s), size, weight);
    if let Some(w) = MEASURE.with(|c| c.borrow().get(&key).copied()) { return w; }
    let w = text_w(hdc, s, size, weight);
    MEASURE.with(|c| {
        let mut m = c.borrow_mut();
        // 换曲库后旧键永远命中不到；整体清空比维护 LRU 便宜，且只在越线那一帧发生
        if m.len() >= 8192 { m.clear(); }
        m.insert(key, w);
    });
    w
}

/// 一行文字的统一出口：**截断 + 垂直居中**一次做完。
///
/// 全项目原本有 38 处手写「`ellipsize(...)` 再 `text_center_y(...)`」三步曲，
/// 每处还要自己算可用宽度。改一次字号要改 38 个地方，宽度算漏就是压到相邻列。
/// 新代码一律走这里；已有调用点按文件逐步迁移。
pub(crate) unsafe fn label(hdc: HDC, text: &str, x: f32, cy: f32,
                           max_w: f32, color: u32, size: i32, weight: i32) {
    if text.is_empty() { return; }
    let s = ellipsize(hdc, text, size, weight, max_w.max(8.0) as i32);
    text_center_y(hdc, &s, x, cy, color, size, weight);
}

/// 右对齐版（时长、计数、右列信息）。
pub(crate) unsafe fn label_right(hdc: HDC, text: &str, x_right: f32, cy: f32,
                                 max_w: f32, color: u32, size: i32, weight: i32) {
    if text.is_empty() { return; }
    let s = ellipsize(hdc, text, size, weight, max_w.max(8.0) as i32);
    text_right_center_y(hdc, &s, x_right, cy, color, size, weight);
}

/// 顶部对齐版（`text` 的语义是"文字顶边 y"，用于多行块、卡片标题、列表副标题）。
pub(crate) unsafe fn label_top(hdc: HDC, txt: &str, x: f32, y_top: f32,
                               max_w: f32, color: u32, size: i32, weight: i32) {
    if txt.is_empty() { return; }
    let s = ellipsize(hdc, txt, size, weight, max_w.max(8.0) as i32);
    text(hdc, &s, x as i32, y_top as i32, color, size, weight);
}

pub(crate) unsafe fn ellipsize(hdc: HDC, s: &str, size: i32, weight: i32, max_w: i32) -> String {
    let key = (fnv(s), max_w, size, weight);
    if let Some(v) = ELLIPSIS.with(|c| c.borrow().get(&key).cloned()) { return v; }
    let out = if text_w_cached(hdc, s, size, weight) <= max_w {
        s.to_string()
    } else {
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let mut cand: String = chars[..mid].iter().collect();
            cand.push('…');
            if text_w_cached(hdc, &cand, size, weight) <= max_w { lo = mid } else { hi = mid - 1 }
        }
        let mut o: String = chars[..lo].iter().collect();
        o.push('…');
        o
    };
    ELLIPSIS.with(|c| {
        let mut m = c.borrow_mut();
        if m.len() >= 2048 { m.clear(); }
        m.insert(key, out.clone());
    });
    out
}

// ---------------------------------------------------------------------------
// Cover cache: decoded on a worker thread, rounded + masked there, disposed the
// moment a card leaves the viewport.
// ---------------------------------------------------------------------------
pub(crate) const COVER_PX: i32 = 160;

pub(crate) const COVER_RADIUS: f32 = 12.0;

// ---------------------------------------------------------------------------
// Primitives
// ---------------------------------------------------------------------------
/// 阴影已统一到 `render::elevate`：预渲染九宫格贴图，浅色暖灰低 alpha、深色纯黑。
/// 旧的多层实心矩形实现会产生硬边台阶，已删除。

/// Cover art with rounded corners: GDI+ has no rounded blit, so clip to a path.
///
/// The clip is saved and restored around the blit. Calling `GdipResetClip` here
/// (as this used to) also threw away the *caller's* viewport rect, so every card
/// after the first one drew outside the list: covers scrolled over the header
/// and off the top of the window.
/// 画封面。`src` 是源图边长（160 或 72），尺寸在 `draw_cover` 里定。
///
/// **圆角必须用「填充」而不是「裁剪」**：GDI+ 的 `SetClipPath` 是硬裁剪，
/// 不受 `SmoothingMode` 影响，所以以前靠裁剪画出来的圆角永远带台阶。
/// 现在把源图做成纹理画刷、缩放铺满目标矩形，再用 `FillPath` 填圆角路径，
/// 边缘走抗锯齿，160→40 这种大幅缩小时也不会出现锯齿。
unsafe fn blit_cover(g: *mut c_void, img: *mut c_void, src: i32,
                     x: f32, y: f32, size: f32, radius: f32) {
    // 落点对齐整像素：滚动时 y 是小数，半像素落点会让整张图发虚、边缘发毛
    let x = x.round();
    let y = y.round();
    let p = rounded_path(x, y, size, size, radius);
    if p.is_null() { return; }
    GdipSetInterpolationMode(g, 7);   // HighQualityBicubic
    GdipSetSmoothingMode(g, 4);       // AntiAlias：FillPath 的圆角靠它变平滑
    GdipSetPixelOffsetMode(g, 4);     // Half：让 160→40 这种缩放不偏半像素
    let mut brush: *mut c_void = ptr::null_mut();
    // WrapModeTile(0) + 目标矩形 = 把 src×src 的图正好映射到 x,y,size,size 一次
    if GdipCreateTexture2(img, 0, x, y, size, size, &mut brush) == 0 && !brush.is_null() {
        GdipFillPath(g, brush, p);
        GdipDeleteBrush(brush);
    } else {
        // 极老系统上取不到纹理画刷时退回裁剪路径（会带齿，但不会不显示）
        let mut saved: u32 = 0;
        let ok = GdipSaveGraphics(g, &mut saved) == 0;
        GdipSetClipPath(g, p, 1);
        GdipDrawImageRectRect(g, img, x, y, size, size, 0.0, 0.0,
            src as f32, src as f32, 2,
            ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        if ok { GdipRestoreGraphics(g, saved); } else { GdipResetClip(g); }
    }
    GdipDeletePath(p);
    // 极淡的 1px 收口线：只用来在浅色背景上把封面边缘"立"住，不负责遮锯齿
    let ring = rounded_path(x + 0.5, y + 0.5, size - 1.0, size - 1.0, radius - 0.5);
    if !ring.is_null() {
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(crate::theme::hov(14), 1.0, 2, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, ring);
            GdipDeletePen(pen);
        }
        GdipDeletePath(ring);
    }
}

pub(crate) unsafe fn draw_cover(g: *mut c_void, img: *mut c_void, x: f32, y: f32,
                                size: f32, radius: f32) {
    blit_cover(g, img, COVER_PX, x, y, size, radius);
}

pub(crate) unsafe fn glyph_play(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // 新集 #1：空心三角，顶点朝右、底边竖直在左，圆角接点
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let (hw, hh) = (s * 0.30, s * 0.36);
    let tip = cx + hw + s * 0.04;
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - hw, cy - hh, tip, cy);
    GdipAddPathLine(p, tip, cy, cx - hw, cy + hh);
    GdipClosePathFigure(p);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_pause(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // 新集 #2：两条空心胶囊，左右对称
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let (bw, bh) = (s * 0.20, s * 0.72);
    let half = s * 0.19;                      // 胶囊中心到中轴的偏移
    for c in [cx - half, cx + half] {
        let p = rounded_path(c - bw * 0.5, cy - bh * 0.5, bw, bh, bw * 0.5);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
    }
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_skip(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    // 新集 #3/#4：空心三角 + 贴边竖线（圆头线）
    // dir=-1 上一首 |◀（竖线左、三角顶点朝左），dir=+1 下一首 ▶|（三角顶点朝右、竖线右）
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let (hw, hh) = (s * 0.30, s * 0.36);
    let bar_x = cx + dir * s * 0.40;
    GdipDrawLine(g, pen, bar_x, cy - hh, bar_x, cy + hh);
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let base = cx - dir * s * 0.26;
    let tip = cx + dir * hw;
    GdipAddPathLine(p, base, cy - hh, tip, cy);
    GdipAddPathLine(p, tip, cy, base, cy + hh);
    GdipClosePathFigure(p);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

/// 实心三角形（图标箭头头用）
unsafe fn fill_triangle(g: *mut c_void, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: u32) {
    let mut p: *mut c_void = ptr::null_mut();
    if GdipCreatePath(0, &mut p) != 0 || p.is_null() { return; }
    GdipAddPathLine(p, a.0, a.1, b.0, b.1);
    GdipAddPathLine(p, b.0, b.1, c.0, c.1);
    GdipAddPathLine(p, c.0, c.1, a.0, a.1);
    GdipClosePathFigure(p);
    let brush = solid_fill(color);
    if !brush.is_null() {
        GdipFillPath(g, brush, p);
    }
    GdipDeletePath(p);
}

/// 循环类的共用底（按参考图整体重画，不沿用旧的圆角矩形环）：
/// 两段圆弧——上弧 200°→330°、下弧 20°→150°——在对角留出两处缺口，
/// 每个缺口放一个沿顺时针方向的实心三角，构成"双箭头回环"。
unsafe fn cycle_ring(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let r = s * 0.33;
    for (start, sweep) in [(200.0f32, 130.0f32), (20.0f32, 130.0f32)] {
        let mut p: *mut c_void = ptr::null_mut();
        if GdipCreatePath(0, &mut p) != 0 || p.is_null() { continue; }
        GdipAddPathArc(p, cx - r, cy - r, r * 2.0, r * 2.0, start, sweep);
        GdipDrawPath(g, pen, p);
        GdipDeletePath(p);
    }
    GdipDeletePen(pen);

    // 两处弧端的实心出口箭头：位置在弧端，指向沿顺时针切线（下一个缺口）
    for (end_deg, dir_deg) in [(330.0f32, 60.0f32), (150.0f32, 240.0f32)] {
        let a = end_deg * std::f32::consts::PI / 180.0;
        let d = dir_deg * std::f32::consts::PI / 180.0;
        let (px, py) = (cx + r * a.cos(), cy + r * a.sin());
        let (ux, uy) = (d.cos(), d.sin());
        let (nx, ny) = (-d.sin(), d.cos());
        let (len, half) = (s * 0.17, s * 0.11);
        fill_triangle(g,
            (px + ux * len, py + uy * len),
            (px + nx * half, py + ny * half),
            (px - nx * half, py - ny * half),
            color);
    }
}

/// 列表循环：双箭头回环（与「播放队列」的三横线彻底区分）
pub(crate) unsafe fn glyph_loop(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    cycle_ring(g, cx, cy, s, color);
}

/// 单曲循环：同一个双箭头回环 + 环内数字 1（参考图的表达）。
/// 1 = 0.34s 高的圆头竖干 + 左上斜帽，笔画宽取图标描边（1.4–1.8px）；
/// 16px 时环内净空 9px、数字 5.4px 高，8px 时净空 4px、数字 2.7px 高，均不触环。
pub(crate) unsafe fn glyph_single(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    cycle_ring(g, cx, cy, s, color);
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let x = cx + s * 0.02;
    GdipDrawLine(g, pen, x, cy - s * 0.17, x, cy + s * 0.17);
    GdipDrawLine(g, pen, cx - s * 0.09, cy - s * 0.05, x, cy - s * 0.17);
    GdipDeletePen(pen);
}

/// 随机播放：两条交叉折线 + 左端短引线 + 右端两个**实心三角**箭头
/// （参考图是实心箭头，不是 chevron；交叉点靠右，形成"分流"）。
pub(crate) unsafe fn glyph_shuffle(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let (l, r, h) = (cx - s * 0.40, cx + s * 0.28, s * 0.26);
    let mx = cx + s * 0.02;
    // 左端两条短线头
    GdipDrawLine(g, pen, l - s * 0.10, cy - h, l, cy - h);
    GdipDrawLine(g, pen, l - s * 0.10, cy + h, l, cy + h);
    // 两条交叉线
    GdipDrawLine(g, pen, l, cy - h, mx, cy + h);
    GdipDrawLine(g, pen, l, cy + h, mx, cy - h);
    // 交叉后平出到右侧
    GdipDrawLine(g, pen, mx, cy - h, r, cy - h);
    GdipDrawLine(g, pen, mx, cy + h, r, cy + h);
    GdipDeletePen(pen);
    // 右端两枚实心箭头，水平朝右
    for sign in [-1.0f32, 1.0] {
        let y = cy + sign * h;
        fill_triangle(g,
            (r + s * 0.16, y),
            (r - s * 0.02, y - s * 0.10),
            (r - s * 0.02, y + s * 0.10),
            color);
    }
}

pub(crate) unsafe fn glyph_search(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let pen = icon_pen(color, r);
    if pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDrawLine(g, pen, cx + r * 0.7, cy + r * 0.7, cx + r * 1.4, cy + r * 1.4);
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_chevron(g: *mut c_void, cx: f32, cy: f32, s: f32, dir: f32, color: u32) {
    let pen = icon_pen(color, s);
    if pen.is_null() { return; }
    GdipDrawLine(g, pen, cx + dir * s * 0.28, cy - s * 0.44, cx - dir * s * 0.20, cy);
    GdipDrawLine(g, pen, cx - dir * s * 0.20, cy, cx + dir * s * 0.28, cy + s * 0.44);
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_disc(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let pen = icon_pen(color, r);
    if pen.is_null() { return; }
    let p = ellipse_path(cx - r, cy - r, r * 2.0, r * 2.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    fill_round(g, cx - r * 0.22, cy - r * 0.22, r * 0.44, r * 0.44, r * 0.22, color);
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_list(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // SF Symbols line.3.horizontal：三条等长横线，外接框 1.0s
    // 线宽与底栏其余图标（1.4~1.8px）对齐，避免右侧控件组一粗一细
    let lw = (s * 0.10).max(1.4);
    for i in 0..3 {
        let y = cy - s * 0.30 + i as f32 * s * 0.30;
        fill_round(g, cx - s * 0.46, y - lw * 0.5, s * 0.92, lw, lw * 0.5, color);
    }
}


/// 进入沉浸页（全屏歌词）：对角双箭头 ↗↙，全屏/展开的通用语汇。
/// 底栏按钮的真实动作是"切到沉浸歌词页"，所以不再用歌词气泡。
pub(crate) unsafe fn glyph_expand(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let (o, i, w) = (s * 0.42, s * 0.06, s * 0.24);   // 端点 / 内侧起点 / 箭头翼长
    // 右上角
    GdipDrawLine(g, pen, cx + i, cy - i, cx + o, cy - o);
    GdipDrawLine(g, pen, cx + o, cy - o, cx + o - w, cy - o);
    GdipDrawLine(g, pen, cx + o, cy - o, cx + o, cy - o + w);
    // 左下角
    GdipDrawLine(g, pen, cx - i, cy + i, cx - o, cy + o);
    GdipDrawLine(g, pen, cx - o, cy + o, cx - o + w, cy + o);
    GdipDrawLine(g, pen, cx - o, cy + o, cx - o, cy + o - w);
    GdipDeletePen(pen);
}

pub(crate) unsafe fn glyph_speaker(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    // 新集 #9：空心喇叭本体 + 一条声波弧线（16px 下两条弧会糊成块）
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathLine(p, cx - s * 0.48, cy - s * 0.20, cx - s * 0.18, cy - s * 0.20);
    GdipAddPathLine(p, cx - s * 0.18, cy - s * 0.20, cx + s * 0.14, cy - s * 0.48);
    GdipAddPathLine(p, cx + s * 0.14, cy - s * 0.48, cx + s * 0.14, cy + s * 0.48);
    GdipAddPathLine(p, cx + s * 0.14, cy + s * 0.48, cx - s * 0.18, cy + s * 0.20);
    GdipAddPathLine(p, cx - s * 0.18, cy + s * 0.20, cx - s * 0.48, cy + s * 0.20);
    GdipClosePathFigure(p);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    // 右侧声波弧线（单弧）
    let mut arc1: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut arc1);
    GdipAddPathArc(arc1, cx + s * 0.18, cy - s * 0.30, s * 0.64, s * 0.64, -70.0, 140.0);
    GdipDrawPath(g, pen, arc1);
    GdipDeletePath(arc1);
    GdipDeletePen(pen);
}

/// 空心红心：新图标集 #12，收藏与否仍由调用方传 accent / dim 区分（外接框约 1.0s×0.92s）

pub(crate) unsafe fn ellipse_path(x: f32, y: f32, w: f32, h: f32) -> *mut c_void {
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathEllipse(p, x, y, w, h);
    GdipClosePathFigure(p);
    p
}

/// Solid fill straight through GDI: no brush lifetime to manage.
pub(crate) unsafe fn fill_rect_gdi(dc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let brush = gdi_brush(color);
    if brush == 0 { return; }
    let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    FillRect(dc, &mut r, brush as *mut _);
}

/// GDI 侧视口裁剪。GDI+ 的 clip 管不到 `TextOutW`，滚动时行文字会漏到表头上；
/// 必须另设一个 DC 区域。返回值交给 `clip_pop` 恢复（`RestoreDC` 连裁剪带回来）。
pub(crate) unsafe fn clip_push(dc: HDC, x: i32, y: i32, w: i32, h: i32) -> i32 {
    let saved = SaveDC(dc);
    IntersectClipRect(dc, x, y, x + w, y + h);
    saved
}

pub(crate) unsafe fn clip_pop(dc: HDC, saved: i32) {
    if saved != 0 {
        RestoreDC(dc, saved);
    }
}

/// GDI + GDI+ **双份**裁剪：所有滚动容器都必须用这一对。
/// 只裁 DC 挡不住 GDI+ 的填充（高亮块、徽章、封面），只裁 GDI+ 挡不住 `TextOutW`，
/// 少了任意一半，行内容就会爬过表头 / 越出面板底部。
pub(crate) unsafe fn clip_begin(g: *mut c_void, dc: HDC,
                                x: f32, y: f32, w: f32, h: f32) -> (i32, u32) {
    let dc_state = clip_push(dc, x.round() as i32, y.round() as i32,
                             w.round() as i32, h.round() as i32);
    let mut gs: u32 = 0;
    if GdipSaveGraphics(g, &mut gs) == 0 {
        GdipSetClipRect(g, x, y, w, h, 1);
    } else {
        gs = 0;
    }
    (dc_state, gs)
}

pub(crate) unsafe fn clip_end(g: *mut c_void, dc: HDC, st: (i32, u32)) {
    let (dc_state, gs) = st;
    if gs != 0 { GdipRestoreGraphics(g, gs); }
    clip_pop(dc, dc_state);
}

// ---------------------------------------------------------------------------
// 侧栏导航图标：与 glyph_* 同一套语言（空心、`icon_pen_line` 统一描边）
// 每个图标都按 `s`（约 13px 的视觉边长）等比缩放，调用方只给中心点。
// ---------------------------------------------------------------------------

/// 双八分音符（全部歌曲）
pub(crate) unsafe fn glyph_note(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (w, h) = (s * 0.92, s);
    // 两个符头（略倾斜的椭圆）
    GdipAddPathEllipse(p, cx - w * 0.50, cy + h * 0.16, w * 0.34, h * 0.24);
    GdipAddPathEllipse(p, cx + w * 0.14, cy + h * 0.02, w * 0.34, h * 0.24);
    // 两根符杆 + 顶部横梁
    GdipAddPathLine(p, cx - w * 0.16, cy + h * 0.26, cx - w * 0.16, cy - h * 0.38);
    GdipAddPathLine(p, cx + w * 0.48, cy + h * 0.12, cx + w * 0.48, cy - h * 0.48);
    GdipAddPathLine(p, cx - w * 0.16, cy - h * 0.38, cx + w * 0.48, cy - h * 0.48);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

/// 人形（歌手）：圆头 + 肩弧
pub(crate) unsafe fn glyph_person(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (w, h) = (s * 0.86, s);
    // 头
    GdipAddPathEllipse(p, cx - w * 0.26, cy - h * 0.46, w * 0.52, h * 0.44);
    // 肩：一段自左向右的圆弧
    GdipAddPathArc(p, cx - w * 0.48, cy + h * 0.10, w * 0.96, h * 0.74, 180.0, 180.0);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

/// 时钟（最近播放）：圆 + 两根指针
pub(crate) unsafe fn glyph_clock(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let (w, h) = (s * 0.94, s * 0.94);
    GdipAddPathEllipse(p, cx - w * 0.5, cy - h * 0.5, w, h);
    GdipAddPathLine(p, cx, cy - h * 0.24, cx, cy);
    GdipAddPathLine(p, cx, cy, cx + w * 0.22, cy + h * 0.14);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

/// 三条滑块（设置）：每行一根横线 + 一个位置不同的圆点
pub(crate) unsafe fn glyph_sliders(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let w = s * 0.86;
    let gap = s * 0.30;
    for (k, knob) in [0.30f32, -0.25, 0.10].iter().enumerate() {
        let y = cy - gap + k as f32 * gap;
        GdipAddPathLine(p, cx - w * 0.5, y, cx + w * 0.5, y);
        GdipAddPathEllipse(p, cx + w * knob - 1.7, y - 1.7, 3.4, 3.4);
    }
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}

/// 三条横线（播放队列）：长度递减，像一段列表
pub(crate) unsafe fn glyph_queue(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let pen = icon_pen_line(color, s);
    if pen.is_null() { return; }
    let mut p: *mut c_void = ptr::null_mut();
    GdipCreatePath(0, &mut p);
    let w = s * 0.84;
    let gap = s * 0.30;
    GdipAddPathLine(p, cx - w * 0.5, cy - gap, cx + w * 0.5, cy - gap);
    GdipAddPathLine(p, cx - w * 0.5, cy, cx + w * 0.22, cy);
    GdipAddPathLine(p, cx - w * 0.5, cy + gap, cx + w * 0.36, cy + gap);
    GdipDrawPath(g, pen, p);
    GdipDeletePath(p);
    GdipDeletePen(pen);
}
