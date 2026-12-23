//! 整帧与分区合成：后备缓冲、脏矩形调度。
pub(crate) mod cover;
pub(crate) mod elevate;
pub(crate) mod gfx;
use std::ptr;
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HGDIOBJ, HBITMAP, HWND, RECT};
use winapi::um::wingdi::{CreateDIBSection, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BI_RGB, DIB_RGB_COLORS};
use winapi::um::winuser::GetClientRect;
use crate::audio::Audio;
use crate::render::gfx::{
    clip_pop, clip_push, fill_rect_gdi,
    GdipRestoreGraphics, GdipSaveGraphics, GdipSetClipRect, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
};
use crate::layout::{Layout, TITLE_H};
use crate::state::State;
use crate::theme::c_bg;
use crate::ui::content::draw_main;
use crate::ui::immersive::{ImmBg, draw_immersive};
use crate::ui::player_bar::{draw_bar_chrome, draw_vol_live};
use crate::ui::sidebar::draw_sidebar;
use crate::ui::top_bar::draw_titlebar;

/// 窗口外框描边：设计稿 `.app{border:1px solid var(--line-2)}` 的内描边。
///
/// 圆角跟随窗口真实轮廓：Win11 用 DWM 系统圆角（8px），Win10 直角。
/// 画在最顶层，压住内容边缘 1px；最大化时系统去掉圆角与阴影，这里也不画。
unsafe fn draw_window_border(g: *mut c_void, l: &Layout) {
    let hwnd = crate::l_hwnd();
    if !hwnd.is_null() && winapi::um::winuser::IsZoomed(hwnd) != 0 {
        return;
    }
    let outer = crate::platform::frame_corner_radius();
    let radius = (outer - 0.5).max(0.0);
    crate::ui::widgets::stroke_round(g, 0.0, 0.0, l.w, l.h, radius, crate::theme::g_line2());
}

/// 背景填充的统一出口：有取色渐变就铺渐变，没有就退回纯色。
///
/// 增量重绘（`paint_panels`）**必须**走这里 —— 直接用纯色会在渐变背景上
/// 盖出一个个方块，那是最容易露馅的低级错误。
unsafe fn bg_fill(bb: HDC, x: i32, y: i32, w: i32, h: i32) {
    // 扁平化：整窗只有一个底色。不再按封面取色做渐变——
    // 那是"画中画"观感的另一半来源，也让表头/侧栏的局部重绘永远对不齐。
    fill_rect_gdi(bb, x, y, w, h, c_bg());
}

// ---------------------------------------------------------------------------
// Front buffer
// ---------------------------------------------------------------------------
pub(crate) struct BackBuffer {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

impl Default for BackBuffer {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0 }
    }
}

impl BackBuffer {
    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }
    /// `true` means the surface was recreated and everything must be repainted.
    pub(crate) unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32) -> bool {
        if !self.dc.is_null() && self.w == w && self.h == h { return false; }
        self.release();
        if w <= 0 || h <= 0 { return false; }
        let dc = CreateCompatibleDC(ref_dc);
        if dc.is_null() { return false; }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = ptr::null_mut();
        let bmp = CreateDIBSection(ref_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { DeleteDC(dc); return false; }
        ptr::write_bytes(bits as *mut u8, 0xFF, (w as usize) * (h as usize) * 4);
        let old = SelectObject(dc, bmp as HGDIOBJ);
        *self = Self { dc, bmp, old, w, h };
        true
    }
}

// ---------------------------------------------------------------------------
// Frame composition
// ---------------------------------------------------------------------------
pub(crate) unsafe fn paint_all(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                    l: &Layout, imm: &mut ImmBg) {
    GdipSetSmoothingMode(g, 4);
    GdipSetPixelOffsetMode(g, 2);
    crate::render::gfx::bind_g(g);
    s.playing = a.shared.playing.load(Ordering::Relaxed);
    bg_fill(bb, 0, 0, l.w as i32, l.h as i32);
    if s.immersive {
        draw_immersive(g, hdc, bb, s, a, l, imm);
        crate::ui::confirm::draw(g, hdc, s, l);
        crate::ui::tip::draw_toast(g, hdc, s, l);
        draw_window_border(g, l);
        return;
    }
    if s.view == crate::state::View::Settings {
        // 设置页是整窗覆盖，不走主区框架
        draw_main(g, hdc, s, l);
    } else {
        draw_titlebar(g, hdc, s, l);
        draw_sidebar(g, hdc, s, l);
        draw_main(g, hdc, s, l);
    }
    // 页面过渡：新页面从底色里淡入（§2.3.3）。只盖内容区 ——
    // 标题条与底栏不参与，避免整窗闪一下；设置页是整窗覆盖，也不加。
    if s.view != crate::state::View::Settings {
        let p = crate::anim::progress(s.anim_page_at, crate::anim::now_ms(), crate::anim::D_PAGE);
        crate::render::gfx::fade_overlay(g, l.main_x, l.main_y, l.main_w, l.main_h, p);
    }
    // 底栏直接绘制：省下 ~0.7MB 的缓存位图。底栏本来就是低频重绘，
    // 每帧多 200 个图元（2–3ms）换来一整块内存，划算。
    if s.view != crate::state::View::Settings {
        draw_bar_chrome(g, hdc, s, a, l);
    }
    // 音量浮层画在底栏之上、弹层之下（浮层会越过 bar_panel 顶边，不能裁在面板里）
    if s.view != crate::state::View::Settings {
        draw_vol_live(g, s, a, l);
    }
    crate::ui::queue::draw(g, hdc, s, l);
    // 队列弹窗淡入（§2.3.3）：画完之后再盖底色蒙版
    {
        let p = crate::anim::progress(s.anim_pop_at, crate::anim::now_ms(), crate::anim::D_POP);
        let r = l.queue_rect();
        crate::render::gfx::fade_overlay(g, r.left as f32, r.top as f32,
                                         (r.right - r.left) as f32,
                                         (r.bottom - r.top) as f32, p);
    }
    // 右键菜单是最顶层：压过播放队列弹窗
    crate::ui::ctx::draw(g, hdc, s, l);
    // 关闭确认框是模态覆盖层，压在所有东西之上
    crate::ui::confirm::draw(g, hdc, s, l);
    // 悬浮提示是最顶层：图标键说明 / 进度拖拽时间都由它统一出
    crate::ui::tip::draw(g, hdc, s, l);
    crate::ui::tip::draw_toast(g, hdc, s, l);
    draw_window_border(g, l);
}

/// 面板级重绘裁剪：GDI 侧管 `fill_rect_gdi`，GDI+ 侧管 `elevate` / 圆角。
/// 两层都裁到面板矩形，防止阴影画到面板之外、与邻居面板的旧像素逐帧叠加。
unsafe fn clip_panel(g: *mut c_void, dc: HDC, r: RECT) -> (i32, u32, bool) {
    let saved = clip_push(dc, r.left, r.top, r.right - r.left, r.bottom - r.top);
    let mut gs: u32 = 0;
    let ok = GdipSaveGraphics(g, &mut gs) == 0;
    GdipSetClipRect(g, r.left as f32, r.top as f32,
                    (r.right - r.left) as f32, (r.bottom - r.top) as f32, 1);
    (saved, gs, ok)
}

unsafe fn unclip_panel(g: *mut c_void, dc: HDC, st: (i32, u32, bool)) {
    let (saved, gs, ok) = st;
    if ok { GdipRestoreGraphics(g, gs); }
    clip_pop(dc, saved);
}

// 绘制协调器天然要拿整帧上下文；拆参数只会把调用点变长
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_panels(g: *mut c_void, hdc: HDC, bb: HDC, s: &mut State, a: &Audio,
                       l: &Layout, imm: &mut ImmBg, dirty: &RECT) -> RECT {
    GdipSetSmoothingMode(g, 4);
    GdipSetPixelOffsetMode(g, 2);
    crate::render::gfx::bind_g(g);
    s.playing = a.shared.playing.load(Ordering::Relaxed);

    let mut acc = RECT { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };
    let touched = |r: RECT, acc: &mut RECT| {
        if r.right <= dirty.left || r.left >= dirty.right
            || r.bottom <= dirty.top || r.top >= dirty.bottom {
            return false;
        }
        acc.left = acc.left.min(r.left);
        acc.top = acc.top.min(r.top);
        acc.right = acc.right.max(r.right);
        acc.bottom = acc.bottom.max(r.bottom);
        true
    };

    if s.immersive {
        // the immersive page owns the whole window; repaint it as one piece
        bg_fill(bb, 0, 0, l.w as i32, l.h as i32);
        draw_immersive(g, hdc, bb, s, a, l, imm);
        crate::ui::tip::draw_toast(g, hdc, s, l);
        draw_window_border(g, l);
        acc.left = 0; acc.top = 0; acc.right = l.w as i32; acc.bottom = l.h as i32;
        return acc;
    }
    if s.view == crate::state::View::Settings {
        // 设置页整窗覆盖：任何脏区都整窗重画
        bg_fill(bb, 0, 0, l.w as i32, l.h as i32);
        draw_main(g, hdc, s, l);
        crate::ui::tip::draw_toast(g, hdc, s, l);
        draw_window_border(g, l);
        acc.left = 0; acc.top = 0; acc.right = l.w as i32; acc.bottom = l.h as i32;
        return acc;
    }

    let tp = l.title_panel();
    if touched(tp, &mut acc) {
        let st = clip_panel(g, bb, tp);
        bg_fill(bb, 0, 0, l.w as i32, TITLE_H as i32);
        draw_titlebar(g, hdc, s, l);
        unclip_panel(g, bb, st);
    }
    let side = l.side_panel();
    if touched(side, &mut acc) {
        let st = clip_panel(g, bb, side);
        bg_fill(bb, side.left, side.top, side.right - side.left, side.bottom - side.top);
        draw_sidebar(g, hdc, s, l);
        unclip_panel(g, bb, st);
    }
    let main = l.main_panel();
    if touched(main, &mut acc) {
        let st = clip_panel(g, bb, main);
        bg_fill(bb, main.left, main.top, main.right - main.left, main.bottom - main.top);
        draw_main(g, hdc, s, l);
        unclip_panel(g, bb, st);
    }
    let bar = l.bar_panel();
    if touched(bar, &mut acc) {
        let st = clip_panel(g, bb, bar);
        // 必须先铺底色：以前直接叠画，进度线越叠越黑、标题被反复描边，
        // 悬浮时看着就是"字一会儿粗一会儿细 + 底栏在闪"。
        bg_fill(bb, bar.left, bar.top, bar.right - bar.left, bar.bottom - bar.top);
        draw_bar_chrome(g, hdc, s, a, l);
        unclip_panel(g, bb, st);
        // 音量浮层越过 bar_panel 顶边，必须在裁剪之外补画
        draw_vol_live(g, s, a, l);
    }
    // 弹窗跨多个面板，打开时上层统一走整帧重绘；这里只兜底增量路径
    if s.queue_open {
        crate::ui::queue::draw(g, hdc, s, l);
    }
    // 弹层各自按**自己的开关**补画：右键菜单开着时任何一次局部重绘都要补画，
    // 否则它会被擦掉、下一帧再画回来（肉眼就是闪）。
    if s.ctx.is_some() {
        crate::ui::ctx::draw(g, hdc, s, l);
    }
    // 悬浮提示跨面板（图标键在底栏、卡片在其上方），放在所有面板之后画
    crate::ui::tip::draw(g, hdc, s, l);
    crate::ui::tip::draw_toast(g, hdc, s, l);
    draw_window_border(g, l);
    acc
}

pub(crate) fn client_size(h: HWND) -> (u32, u32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(h, &mut r) };
    ((r.right-r.left).max(0) as u32, (r.bottom-r.top).max(0) as u32)
}
