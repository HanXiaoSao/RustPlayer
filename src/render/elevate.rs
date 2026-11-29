//! 阴影唯一出口：预渲染九宫格阴影贴图 + 拉伸绘制。
//!
//! 旧实现 `gfx::soft_shadow` 用 3~6 层实心圆角矩形叠出"阴影"，每层都有硬边界，
//! 浅色底上就是一圈一圈的脏灰台阶。这里改成启动时生成一张带 alpha 的贴图：
//! 像素强度按到圆角矩形的有符号距离计算，再用 smoothstep 渐隐；绘制时九宫格
//! 拉伸，四个角保持原尺寸，所以任何长宽比（细长底栏 / 方形封面 / 圆形按钮）
//! 的阴影厚度和圆角都一致。
//!
//! 内存：每张 72×72×4 ≈ 20KB，按 (主题, 级别, 圆角) 懒生成，实测组合不超过 12 张。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;
use winapi::ctypes::c_void;
use crate::render::gfx::{GdipCreateBitmapFromScan0, GdipDrawImageRectRect};
use crate::theme::{is_dark, shadow_col, th};

/// 与 GDI+ 的 PixelFormat32bppARGB 对应（10 | 32<<8）
const PF_ARGB: i32 = 0x200A;
const TEX: usize = 72;
const PAD: f32 = 20.0;
const INNER: f32 = 32.0; // TEX - 2 * PAD
const UNIT_PIXEL: i32 = 2;

/// 阴影级别。Card 用于卡片 / 按钮 / 菜单，Raised 用于底栏 / 沉浸页大封面。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Card,
    Raised,
}

thread_local! {
    /// key = (dark, level, radius)，value = GDI+ Bitmap*
    static CACHE: RefCell<HashMap<(u8, u8, u8), *mut c_void>> = RefCell::new(HashMap::new());
}

/// 圆角矩形的 signed distance：内部为负，边界为 0，向外为正。
#[inline]
fn rounded_sdf(px: f32, py: f32, half: f32, r: f32) -> f32 {
    let qx = px.abs() - (half - r);
    let qy = py.abs() - (half - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// 生成一张阴影贴图。缓冲区交给 GDI+ 直接持有（进程级缓存，不释放）。
unsafe fn make_texture(radius: f32, level: Level) -> *mut c_void {
    let dark = is_dark();
    let theme = th();
    // 主题里已有的 shadow_a / shadow_rgb 是唯一的阴影颜色来源；
    // 旧的 shadow_col() 在这里被复用为 alpha 源，避免两套配置漂移。
    let theme_a = (shadow_col() >> 24) as u8;
    let (tr, tg, tb) = theme.shadow_rgb;
    // 浅色底上纯黑会发青脏，往暖灰拉一半；深色底保持纯黑
    let (cr, cg, cb) = if dark {
        (tr, tg, tb)
    } else {
        (
            ((tr as u16 + 56) / 2) as u8,
            ((tg as u16 + 50) / 2) as u8,
            ((tb as u16 + 46) / 2) as u8,
        )
    };
    let a_max = (theme_a as u16 * if level == Level::Raised { 3 } else { 2 }).min(255) as u8;
    let r = radius.min(INNER * 0.5).max(0.0);
    let half = INNER * 0.5;

    // 用 u32 缓冲保证 4 字节对齐（32bpp 位图），一个像素一次写入
    let mut buf = vec![0u32; TEX * TEX];
    for y in 0..TEX {
        let py = y as f32 + 0.5 - TEX as f32 * 0.5;
        for x in 0..TEX {
            let px = x as f32 + 0.5 - TEX as f32 * 0.5;
            let d = rounded_sdf(px, py, half, r);
            let t = (1.0 - d / PAD).clamp(0.0, 1.0);
            // smoothstep：边界处导数为 0，不会出现硬切边
            let a = (a_max as f32 * t * t * (3.0 - 2.0 * t)).round() as u8;
            buf[y * TEX + x] = ((a as u32) << 24)
                | ((cr as u32) << 16) | ((cg as u32) << 8) | (cb as u32);
        }
    }
    let pixels = Box::leak(buf.into_boxed_slice());
    let mut bmp: *mut c_void = ptr::null_mut();
    if GdipCreateBitmapFromScan0(
        TEX as i32,
        TEX as i32,
        (TEX * 4) as i32,
        PF_ARGB,
        pixels.as_mut_ptr() as *mut u8,
        &mut bmp,
    ) != 0 || bmp.is_null()
    {
        return ptr::null_mut();
    }
    bmp
}

unsafe fn texture(radius: f32, level: Level) -> *mut c_void {
    let key = (
        if is_dark() { 1 } else { 0 },
        if level == Level::Raised { 1 } else { 0 },
        radius.round().clamp(0.0, 255.0) as u8,
    );
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(&b) = c.get(&key) {
            return b;
        }
        let b = make_texture(radius, level);
        c.insert(key, b);
        b
    })
}

/// 在 `rect` 周围画阴影。四个角按原尺寸贴图，四条边拉伸；
/// 中心块完全被内容覆盖，直接跳过（少一次 blit）。
pub(crate) unsafe fn elevate(
    g: *mut c_void,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    level: Level,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let bmp = texture(radius, level);
    if bmp.is_null() {
        return;
    }
    let dx = x - PAD;
    let dy = y - PAD;
    let tx = [dx, dx + PAD, dx + PAD + w, dx + PAD + w + PAD];
    let ty = [dy, dy + PAD, dy + PAD + h, dy + PAD + h + PAD];
    let s = [0.0f32, PAD, TEX as f32 - PAD, TEX as f32];
    for i in 0..3 {
        for j in 0..3 {
            if i == 1 && j == 1 {
                continue;
            }
            let dw = tx[i + 1] - tx[i];
            let dh = ty[j + 1] - ty[j];
            if dw <= 0.0 || dh <= 0.0 {
                continue;
            }
            GdipDrawImageRectRect(
                g, bmp, tx[i], ty[j], dw, dh, s[i], s[j],
                s[i + 1] - s[i], s[j + 1] - s[j], UNIT_PIXEL,
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut(),
            );
        }
    }
    // 阴影属于 GDI+ 内容：由下一次画文字时的 flush_gp 统一落盘，不在这里逐个 flush
}
