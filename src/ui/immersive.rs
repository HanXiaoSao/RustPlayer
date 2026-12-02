//! 沉浸播放页：模糊背景缓存与歌词滚动。
use std::ptr;
use std::sync::atomic::Ordering;
use winapi::ctypes::c_void;
use winapi::shared::windef::{HDC, HGDIOBJ, HBITMAP};
use winapi::um::wingdi::{CreateDIBSection, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject, SetStretchBltMode, StretchBlt, COLORONCOLOR, BITMAPINFO, BI_RGB, DIB_RGB_COLORS, SRCCOPY};
use crate::audio::Audio;
use crate::render::cover::Cover;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{COVER_PX, GdipCreateFromHDC, GdipCreatePen1, GdipDeleteGraphics, GdipDeletePen, GdipDrawImageRectRect, GdipDrawLine, GdipSetInterpolationMode, ellipsize, fill_rect_gdi, fill_round, glyph_pause, glyph_play, glyph_skip, text, text_right, text_w};
use crate::layout::{Layout, LYR_SLOT, TITLE_H};
use crate::state::State;
use crate::theme::{argb, blend, control_fill, c_dim, c_mute, c_page, c_text, c_text2, g_accent, g_text, ga, hov, rgb, th};
use crate::ui::Hit;

// ---------------------------------------------------------------------------
// Immersive background: the cover at 1/4 resolution, box-blurred three times
// and stretched over the window. A 1600px artwork would cost 4 MB at full size;
// at 1/4 it is 0.26 MB and, being blurred, indistinguishable.
// ---------------------------------------------------------------------------
pub(crate) struct ImmBg {
    pub(crate) dc: HDC,
    pub(crate) bmp: HBITMAP,
    pub(crate) old: HGDIOBJ,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) key: usize,
}

impl Default for ImmBg {
    fn default() -> Self {
        Self { dc: ptr::null_mut(), bmp: ptr::null_mut(), old: ptr::null_mut(), w: 0, h: 0, key: 0 }
    }
}

pub(crate) fn box_blur(src: &[u32], dst: &mut [u32], w: usize, h: usize, r: i32, horizontal: bool) {
    let n = (r * 2 + 1) as u32;
    if horizontal {
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let (mut a, mut rr, mut gg, mut bb) = (0u32, 0u32, 0u32, 0u32);
                for k in -r..=r {
                    let sx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                    let c = src[row + sx];
                    bb += c & 0xFF;
                    gg += (c >> 8) & 0xFF;
                    rr += (c >> 16) & 0xFF;
                    a += (c >> 24) & 0xFF;
                }
                dst[row + x] = ((a / n) << 24) | ((rr / n) << 16) | ((gg / n) << 8) | (bb / n);
            }
        }
    } else {
        for y in 0..h {
            for x in 0..w {
                let (mut a, mut rr, mut gg, mut bb) = (0u32, 0u32, 0u32, 0u32);
                for k in -r..=r {
                    let sy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                    let c = src[sy * w + x];
                    bb += c & 0xFF;
                    gg += (c >> 8) & 0xFF;
                    rr += (c >> 16) & 0xFF;
                    a += (c >> 24) & 0xFF;
                }
                dst[y * w + x] = ((a / n) << 24) | ((rr / n) << 16) | ((gg / n) << 8) | (bb / n);
            }
        }
    }
}

impl ImmBg {
    pub(crate) unsafe fn release(&mut self) {
        if !self.dc.is_null() {
            if !self.old.is_null() { SelectObject(self.dc, self.old); }
            if !self.bmp.is_null() { DeleteObject(self.bmp as HGDIOBJ); }
            DeleteDC(self.dc);
        }
        *self = Self::default();
    }

    pub(crate) unsafe fn ensure(&mut self, ref_dc: HDC, w: i32, h: i32, cover: Option<&Cover>) {
        let key = cover.map(|c| c.id).unwrap_or(0);
        if !self.dc.is_null() && self.w == w && self.h == h && self.key == key { return; }
        self.release();
        if w <= 0 || h <= 0 { return; }
        let dc = CreateCompatibleDC(ref_dc);
        if dc.is_null() { return; }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of_val(&bmi.bmiHeader) as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { DeleteDC(dc); return; }
        let old = SelectObject(dc, bmp as HGDIOBJ);
        *self = ImmBg { dc, bmp, old, w, h, key };

        // paint the cover into the small surface, then blur it in place
        if let Some(c) = cover {
            let mut g: *mut c_void = ptr::null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                GdipSetInterpolationMode(g, 7);
                let src = c.img;
                if !src.is_null() {
                    GdipDrawImageRectRect(g, src, 0.0, 0.0, w as f32, h as f32,
                        0.0, 0.0, COVER_PX as f32, COVER_PX as f32, 2,
                        ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
                }
                GdipDeleteGraphics(g);
            }
        } else {
            fill_rect_gdi(dc, 0, 0, w, h, c_page());
        }

        let n = (w as usize) * (h as usize);
        let mut buf: Vec<u32> = Vec::with_capacity(n);
        ptr::copy_nonoverlapping(bits as *const u32, buf.as_mut_ptr(), n);
        buf.set_len(n);
        let mut tmp = vec![0u32; n];
        let r = ((w as f32 * 0.05) as i32).clamp(4, 14);
        for _ in 0..3 {
            box_blur(&buf, &mut tmp, w as usize, h as usize, r, true);
            box_blur(&tmp, &mut buf, w as usize, h as usize, r, false);
        }
        // 封面取色：从模糊图算平均色，提饱和后按对角铺一层色调。
        // 全部烘进这张缓存纹理，`paint` 每帧仍然只是一次 StretchBlt ——
        // 不新增纹理，也没有任何逐帧成本。
        let mut sr = 0u64;
        let mut sg = 0u64;
        let mut sb = 0u64;
        for c in buf.iter() {
            sb += (c & 0xFF) as u64;
            sg += ((c >> 8) & 0xFF) as u64;
            sr += ((c >> 16) & 0xFF) as u64;
        }
        let cnt = n.max(1) as f32;
        let (ar, ag, ab) = (sr as f32 / cnt, sg as f32 / cnt, sb as f32 / cnt);
        let lum = 0.299 * ar + 0.587 * ag + 0.114 * ab;
        // 以亮度为轴往外推 1.5 倍：灰扑扑的平均色也能看出色调
        let sat = |v: f32| (lum + (v - lum) * 1.5).clamp(0.0, 255.0);
        let (c1r, c1g, c1b) = (sat(ar), sat(ag), sat(ab));
        let (c2r, c2g, c2b) = (c1r * 0.55, c1g * 0.55, c1b * 0.55);
        for y in 0..h as usize {
            for x in 0..w as usize {
                // 左上 → 右下 的对角渐变
                let t = (x as f32 / w as f32 + y as f32 / h as f32) * 0.5;
                let (tr, tg, tb) = (c1r + (c2r - c1r) * t,
                                    c1g + (c2g - c1g) * t,
                                    c1b + (c2b - c1b) * t);
                let i = y * (w as usize) + x;
                let c = buf[i];
                let br = ((c >> 16) & 0xFF) as f32;
                let bg = ((c >> 8) & 0xFF) as f32;
                let bb = (c & 0xFF) as f32;
                // 只叠 32%：保留模糊图自己的明暗纹理，不至于变成纯色块
                let k = 0.55;
                let nr = (br + (tr - br) * k) as u32;
                let ng = (bg + (tg - bg) * k) as u32;
                let nb = (bb + (tb - bb) * k) as u32;
                buf[i] = (c & 0xFF00_0000) | (nr << 16) | (ng << 8) | nb;
            }
        }
        ptr::copy_nonoverlapping(buf.as_ptr() as *const u8, bits as *mut u8, n * 4);
    }

    pub(crate) unsafe fn paint(&self, dst: HDC, w: i32, h: i32) {
        if self.dc.is_null() { return; }
        SetStretchBltMode(dst, COLORONCOLOR);
        StretchBlt(dst, 0, 0, w, h, self.dc, 0, 0, self.w, self.h, SRCCOPY);
    }
}

// ---------------------------------------------------------------------------
// Immersive now-playing page
// ---------------------------------------------------------------------------
pub(crate) unsafe fn draw_immersive(g: *mut c_void, hdc: HDC, bb: HDC, s: &State, a: &Audio,
                         l: &Layout, imm: &mut ImmBg) {
    let (w, h) = (l.w, l.h);
    let cover = s.album_of_current().and_then(|ai| s.covers.get(&ai));
    // 1/6 分辨率：模糊底图本来就看不出细节，省 0.3MB
    imm.ensure(bb, (w / 6.0) as i32, (h / 6.0) as i32, cover);
    imm.paint(bb, w as i32, h as i32);
    // scrim: the blur must never fight the text
    fill_round(g, 0.0, 0.0, w, h, 0.0,
               argb(th().scrim, th().scrim_rgb.0, th().scrim_rgb.1, th().scrim_rgb.2));

    // ---- 页内控件：左上「返回」、右下「收起」 --------------------------
    // 标题栏那三个键在沉浸页整体隐藏，退出入口收敛到这两个（风格与标题栏一致）
    let bb = l.imm_back_btn();
    let bhot = s.hover_btn == 47;
    let bpress = s.pressed_btn == 47;
    if bhot || bpress {
        fill_round(g, bb.left as f32, bb.top as f32, (bb.right - bb.left) as f32,
                   (bb.bottom - bb.top) as f32, 8.0, control_fill(bhot, bpress));
    }
    let (bcx, bcy) = ((bb.left + bb.right) as f32 * 0.5, (bb.top + bb.bottom) as f32 * 0.5);
    let bcol = if bhot { g_text() } else { ga(215, th().text) };
    let mut bpen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(bcol, 1.6, 2, &mut bpen) == 0 && !bpen.is_null() {
        GdipDrawLine(g, bpen, bcx - 5.0, bcy - 3.0, bcx, bcy + 2.5);
        GdipDrawLine(g, bpen, bcx, bcy + 2.5, bcx + 5.0, bcy - 3.0);
        GdipDeletePen(bpen);
    }

    let cb = l.imm_corner_btn();
    let chot = s.hover_btn == 9;
    let cpress = s.pressed_btn == 9;
    if chot || cpress {
        fill_round(g, cb.left as f32, cb.top as f32, (cb.right - cb.left) as f32,
                   (cb.bottom - cb.top) as f32, 8.0, control_fill(chot, cpress));
    }
    let (ccx, ccy) = ((cb.left + cb.right) as f32 * 0.5, (cb.top + cb.bottom) as f32 * 0.5);
    let ccol = if chot { g_text() } else { ga(215, th().text) };
    let mut cpen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(ccol, 1.6, 2, &mut cpen) == 0 && !cpen.is_null() {
        // 收起：向下箭头落在托盘底座上（与标题栏同一套线条）
        GdipDrawLine(g, cpen, ccx - 4.5, ccy - 3.0, ccx, ccy + 2.5);
        GdipDrawLine(g, cpen, ccx, ccy + 2.5, ccx + 4.5, ccy - 3.0);
        GdipDrawLine(g, cpen, ccx - 6.0, ccy + 5.5, ccx + 6.0, ccy + 5.5);
        GdipDeletePen(cpen);
    }

    // ---- left column -----------------------------------------------------
    let cs = (h * 0.40).min(w * 0.24).clamp(170.0, 330.0);
    let cx = w * 0.26;
    let stack = cs + 210.0;
    let top = ((h - stack) * 0.5).max(70.0);

    elevate(g, cx - cs * 0.5, top, cs, cs, 14.0, Level::Raised);
    if let Some(c) = cover {
        c.paint(g, cx - cs * 0.5, top, cs, 14.0);
    } else {
        fill_round(g, cx - cs * 0.5, top, cs, cs, 10.0, hov(th().cover_ph));
    }

    let ty = top + cs + 26.0;
    if let Some(i) = s.current {
        if let Some(t) = s.tracks.get(i) {
            let title = ellipsize(hdc, &t.title, 21, 700, (w * 0.42) as i32);
            let tw = text_w(hdc, &title, 21, 700);
            text(hdc, &title, (cx - tw as f32 * 0.5) as i32, ty as i32, c_text(), 21, 700);
            let artist = if t.artist.is_empty() { "未知艺术家".to_string() } else { t.artist.clone() };
            let artist = ellipsize(hdc, &artist, 12, 400, (w * 0.42) as i32);
            let aw = text_w(hdc, &artist, 12, 400);
            text(hdc, &artist, (cx - aw as f32 * 0.5) as i32, (ty + 32.0) as i32,
                 c_text2(), 12, 400);
        }
    }

    // progress
    let total = s.current.and_then(|i| s.tracks.get(i)).map(|t| t.duration).unwrap_or(0);
    // 与底栏同一口径；拖动时显示预览，松手才 seek
    let elapsed = match s.prog_prev {
        Some(p) if s.prog_drag => (p * total as f32) as u32,
        _ => (s.shown_elapsed_ms(a.shared.elapsed_ms()) / 1000) as u32,
    };
    let pct = if total > 0 { (elapsed as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let pw = (cs * 1.15).min(w * 0.30);
    let px = cx - pw * 0.5;
    let py = ty + 68.0;
    fill_round(g, px, py, pw, 3.0, 1.5, hov(40));
    if pct > 0.0 {
        fill_round(g, px, py, pw * pct, 3.0, 1.5, g_accent());
        fill_round(g, px + pw * pct - 3.5, py - 2.0, 7.0, 7.0, 3.5, g_text());
    }
    // 时间行在进度条下方：左时间 / 中音质胶囊 / 右时间（Lycia 的排布）
    let rowy = py + 9.0;
    text(hdc, &format!("{}:{:02}", elapsed / 60, elapsed % 60),
         px as i32, rowy as i32, c_dim(), 10, 400);
    text_right(hdc, &format!("{}:{:02}", total / 60, total % 60),
               (px + pw) as i32, rowy as i32, c_dim(), 10, 400);
    if let Some((label, col)) = s.current.and_then(|i| s.tracks.get(i))
        .and_then(crate::ui::list::quality_tag) {
        let tag = if label == "HR" { "Hi-Res Lossless" } else { "SQ Lossless" };
        let tw2 = text_w(hdc, tag, 10, 500) as f32;
        let bw = tw2 + 20.0;
        let bx = cx - bw * 0.5;
        fill_round(g, bx, rowy - 3.0, bw, 16.0, 8.0, hov(24));
        text(hdc, tag, (bx + 10.0) as i32, (rowy + 1.0) as i32, ga(235, col), 10, 500);
    }

    // transport
    let playing = a.shared.playing.load(Ordering::Relaxed);
    let tcy = py + 46.0;
    glyph_skip(g, cx - 74.0, tcy, 20.0, -1.0, ga(200, th().text));
    glyph_skip(g, cx + 74.0, tcy, 20.0, 1.0, ga(200, th().text));
    fill_round(g, cx - 26.0, tcy - 26.0, 52.0, 52.0, 26.0,
               if s.hover_btn == 1 { ga(255, th().accent) } else { g_accent() });
    if playing {
        glyph_pause(g, cx, tcy, 20.0, ga(255, th().on_accent));
    } else {
        glyph_play(g, cx + 2.0, tcy, 20.0, ga(255, th().on_accent));
    }

    // ---- lyrics column ---------------------------------------------------
    let lx = w * 0.50;
    let lw = (w - lx - 56.0).max(160.0);
    let mid_y = h * 0.50;

    if s.lrc.is_empty() {
        let txt = "暂无歌词";
        let tw = text_w(hdc, txt, 15, 400);
        text(hdc, txt, (lx + lw * 0.5 - tw as f32 * 0.5) as i32, (mid_y - 10.0) as i32,
             c_mute(), 15, 400);
        return;
    }

    // s.lrc_y 由 `State::step_anim` 每帧推进（绘制层只读，见 AGENTS §2.6）
    let top_i = (((TITLE_H - mid_y - s.lrc_y) / LYR_SLOT).floor() as i32).max(0);
    let bot_i = (((h - mid_y - s.lrc_y) / LYR_SLOT).ceil() as i32)
        .min(s.lrc.len() as i32 - 1);
    for i in top_i..=bot_i {
        let y = mid_y + i as f32 * LYR_SLOT + s.lrc_y;
        if y < TITLE_H + 10.0 || y > h - 6.0 { continue; }
        let diff = (i - s.lrc_idx).abs();
        // 字号阶梯对标 Lycia：当前 28 / 次行 22 / 更远 19 / 最远 18
        let (px_size, weight) = match diff {
            0 => (28, 600),
            1 => (22, 400),
            2 => (19, 400),
            _ => (18, 400),
        };
        let line = &s.lrc[i as usize].1;
        let tw = text_w(hdc, line, px_size, weight) as f32;
        // distance reads as a fade into the blurred backdrop, never as a hard cut
        let col = match diff {
            0 => c_text(),
            1 => rgb(blend(th().text2, th().page, 0.14)),
            2 => rgb(blend(th().text2, th().page, 0.42)),
            _ => rgb(blend(th().text2, th().page, 0.66)),
        };
        text(hdc, line, (lx + lw * 0.5 - tw * 0.5) as i32, (y - px_size as f32 * 0.6) as i32,
             col, px_size, weight);
    }
}

/// 沉浸页的命中区。几何必须和上面 `draw_immersive` 完全一致（同一份 cs/cx/top/py/tcy），
/// 返回的 btn：1 播放/暂停、2 上一首、3 下一首、38 进度条、39 某句歌词（行号在 `hit.row`）。
/// 以前标题条的 `if s.immersive { return true }` 把整页点击吞掉了，这里补回来。
pub(crate) fn hit(s: &State, w: f32, h: f32, x: f32, y: f32, hit: &mut Hit) {
    // 左上「返回」与右下「收起」优先级最高：几何与 `Layout::imm_back_btn` / `imm_corner_btn` 一致
    if x >= 16.0 && x < 50.0 && y >= 10.0 && y < 40.0 {
        hit.btn = 47;
        return;
    }
    if x >= w - 50.0 && x < w - 16.0 && y >= h - 46.0 && y < h - 16.0 {
        hit.btn = 9;
        return;
    }
    let cs = (h * 0.40).min(w * 0.24).clamp(170.0, 330.0);
    let cx = w * 0.26;
    let stack = cs + 210.0;
    let top = ((h - stack) * 0.5).max(70.0);
    let ty = top + cs + 26.0;
    let pw = (cs * 1.15).min(w * 0.30);
    let px = cx - pw * 0.5;
    let py = ty + 68.0;
    let tcy = py + 46.0;

    // 3px 的进度条太细，命中带上下各放宽到 12px
    if x >= px - 8.0 && x <= px + pw + 8.0 && y >= py - 12.0 && y <= py + 12.0 {
        hit.btn = 38;
        if pw > 0.0 { hit.prog = Some(((x - px) / pw).clamp(0.0, 1.0)); }
        return;
    }
    let dist = |ax: f32, ay: f32| ((x - ax) * (x - ax) + (y - ay) * (y - ay)).sqrt();
    if dist(cx, tcy) < 28.0 { hit.btn = 1; return; }
    if dist(cx - 74.0, tcy) < 24.0 { hit.btn = 2; return; }
    if dist(cx + 74.0, tcy) < 24.0 { hit.btn = 3; return; }

    // 歌词列：点哪句跳到哪句
    if !s.lrc.is_empty() && x >= w * 0.50 - 16.0 {
        let mid_y = h * 0.50;
        let i = ((y - mid_y - s.lrc_y) / LYR_SLOT).round() as i32;
        if i >= 0 && (i as usize) < s.lrc.len() {
            hit.btn = 39;
            hit.row = Some(i as usize);
        }
    }
}
