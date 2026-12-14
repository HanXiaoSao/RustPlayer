//! 图标：矢量路径绘制，唯一入口 `ui::icons::draw`。
//!
//! 设计稿使用统一的线性描边图标（24×24 viewBox，描边 1.7，圆头圆角）。
//! 用 GDI+ 路径实现同一套几何：不依赖系统图标字体，Win10/11 渲染一致，
//! 任意缩放下都是矢量清晰度。所有图标定义集中在这里，调用点只引用 `Icon` 枚举。
use winapi::ctypes::c_void;
use crate::render::gfx::{
    GdipCreatePath, GdipAddPathLine, GdipAddPathArc, GdipAddPathEllipse,
    GdipAddPathRectangle, GdipDeletePath,
    GdipDrawPath, GdipFillPath, GdipDeleteBrush, GdipDeletePen,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub(crate) enum Icon {
    Home,
    Person,
    Disc,
    Music,
    Playlist,
    Queue,
    Folder,
    Search,
    Gear,
    Moon,
    Sun,
    Minimize,
    Maximize,
    Restore,
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Play,
    Pause,
    Prev,
    Next,
    Volume,
    Mute,
    RepeatAll,
    RepeatOne,
    Shuffle,
    Plus,
    Check,
    Trash,
    Grid,
    List,
    Drag,
    Locate,
    Loop,
    Wave,
    Info,
    Headphone,
    Palette,
    Expand,
    More,
}


/// 24×24 逻辑网格 → 实际像素的缩放与平移。
struct Canvas {
    x: f32,
    y: f32,
    s: f32, // size / 24
}
impl Canvas {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.s, self.y + y * self.s)
    }
    fn d(&self, v: f32) -> f32 { v * self.s }
}

/// 统一描边笔：线宽 1.7/24，圆头圆角。
unsafe fn stroke_pen(color: u32, c: &Canvas) -> *mut c_void {
    let w = (c.d(1.7)).max(1.0);
    let mut pen: *mut c_void = std::ptr::null_mut();
    if crate::render::gfx::GdipCreatePen1(color, w, 2, &mut pen) != 0 || pen.is_null() {
        return std::ptr::null_mut();
    }
    crate::render::gfx::GdipSetPenLineCap197819(pen, 2, 2, 2);
    crate::render::gfx::GdipSetPenLineJoin(pen, 2);
    pen
}

unsafe fn line(path: *mut c_void, c: &Canvas, x1: f32, y1: f32, x2: f32, y2: f32) {
    let (ax, ay) = c.p(x1, y1);
    let (bx, by) = c.p(x2, y2);
    GdipAddPathLine(path, ax, ay, bx, by);
}

unsafe fn ellipse(path: *mut c_void, c: &Canvas, cx: f32, cy: f32, rx: f32, ry: f32) {
    let (x, y) = c.p(cx - rx, cy - ry);
    GdipAddPathEllipse(path, x, y, c.d(rx * 2.0), c.d(ry * 2.0));
}

unsafe fn rect(path: *mut c_void, c: &Canvas, x: f32, y: f32, w: f32, h: f32) {
    let (ax, ay) = c.p(x, y);
    GdipAddPathRectangle(path, ax, ay, c.d(w), c.d(h));
}

/// 描边路径绘制。
unsafe fn stroke(g: *mut c_void, path: *mut c_void, pen: *mut c_void) {
    if pen.is_null() { return; }
    GdipDrawPath(g, pen, path);
    GdipDeletePen(pen);
}

/// 填充路径绘制。
unsafe fn fill(g: *mut c_void, path: *mut c_void, color: u32) {
    let mut brush: *mut c_void = std::ptr::null_mut();
    if crate::render::gfx::GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        GdipFillPath(g, brush, path);
        GdipDeleteBrush(brush);
    }
}

/// 绘制一个图标：`(cx, cy)` 是中心，`size` 是视觉边长。
pub(crate) unsafe fn draw(icon: Icon, g: *mut c_void, cx: f32, cy: f32, size: f32, color: u32) {
    let c = Canvas { x: cx - size * 0.5, y: cy - size * 0.5, s: size / 24.0 };
    let mut p: *mut c_void = std::ptr::null_mut();
    if GdipCreatePath(0, &mut p) != 0 || p.is_null() { return; }

    match icon {
        Icon::Home => {
            line(p, &c, 3.5, 10.5, 12.0, 3.5);
            line(p, &c, 12.0, 3.5, 20.5, 10.5);
            line(p, &c, 5.5, 9.5, 5.5, 20.0);
            line(p, &c, 5.5, 20.0, 18.5, 20.0);
            line(p, &c, 18.5, 20.0, 18.5, 9.5);
            line(p, &c, 10.0, 20.0, 10.0, 14.0);
            line(p, &c, 10.0, 14.0, 14.0, 14.0);
            line(p, &c, 14.0, 14.0, 14.0, 20.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Person => {
            ellipse(p, &c, 12.0, 8.0, 3.6, 3.6);
            let (x, y) = c.p(4.8, 12.8);
            GdipAddPathArc(p, x, y, c.d(14.4), c.d(14.4), 180.0, 180.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Disc => {
            ellipse(p, &c, 12.0, 12.0, 9.0, 9.0);
            ellipse(p, &c, 12.0, 12.0, 2.4, 2.4);
            line(p, &c, 12.0, 3.0, 12.0, 9.0);
            line(p, &c, 12.0, 15.0, 12.0, 21.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Music => {
            line(p, &c, 9.0, 18.0, 9.0, 5.0);
            line(p, &c, 9.0, 5.0, 20.0, 3.0);
            line(p, &c, 20.0, 3.0, 20.0, 16.0);
            ellipse(p, &c, 6.0, 18.0, 3.0, 3.0);
            ellipse(p, &c, 17.0, 16.0, 3.0, 3.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Playlist | Icon::Queue => {
            line(p, &c, 4.0, 6.0, 15.0, 6.0);
            line(p, &c, 4.0, 11.0, 15.0, 11.0);
            line(p, &c, 4.0, 16.0, 11.0, 16.0);
            line(p, &c, 18.0, 5.5, 18.0, 15.5);
            ellipse(p, &c, 16.4, 15.8, 2.2, 2.2);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Folder => {
            line(p, &c, 20.0, 19.0, 4.0, 19.0);
            line(p, &c, 4.0, 19.0, 4.0, 5.0);
            line(p, &c, 4.0, 5.0, 8.0, 5.0);
            line(p, &c, 8.0, 5.0, 10.0, 8.0);
            line(p, &c, 10.0, 8.0, 20.0, 8.0);
            line(p, &c, 20.0, 8.0, 20.0, 19.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Search => {
            ellipse(p, &c, 10.5, 10.5, 6.5, 6.5);
            line(p, &c, 15.5, 15.5, 20.0, 20.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Gear => {
            ellipse(p, &c, 12.0, 12.0, 3.2, 3.2);
            line(p, &c, 12.0, 2.8, 12.0, 5.2);
            line(p, &c, 12.0, 18.8, 12.0, 21.2);
            line(p, &c, 4.5, 4.5, 6.2, 6.2);
            line(p, &c, 17.8, 17.8, 19.5, 19.5);
            line(p, &c, 2.8, 12.0, 5.2, 12.0);
            line(p, &c, 18.8, 12.0, 21.2, 12.0);
            line(p, &c, 4.5, 19.5, 6.2, 17.8);
            line(p, &c, 17.8, 6.2, 19.5, 4.5);
            ellipse(p, &c, 12.0, 12.0, 7.6, 7.6);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Moon => {
            // 设计稿月牙：外弧 (20,14.2)→(9.8,4)，内弧反向回到起点
            let (ox, oy) = c.p(9.46, -1.86);
            GdipAddPathArc(p, ox, oy, c.d(16.4), c.d(16.4), 73.4, 123.2);
            let (ix, iy) = c.p(3.455, 3.745);
            GdipAddPathArc(p, ix, iy, c.d(16.8), c.d(16.8), 255.8, -241.6);
            fill(g, p, color);
        }
        Icon::Sun => {
            ellipse(p, &c, 12.0, 12.0, 4.0, 4.0);
            line(p, &c, 12.0, 2.5, 12.0, 4.5);
            line(p, &c, 12.0, 19.5, 12.0, 21.5);
            line(p, &c, 4.6, 4.6, 6.0, 6.0);
            line(p, &c, 18.0, 18.0, 19.4, 19.4);
            line(p, &c, 2.5, 12.0, 4.5, 12.0);
            line(p, &c, 19.5, 12.0, 21.5, 12.0);
            line(p, &c, 4.6, 19.4, 6.0, 18.0);
            line(p, &c, 18.0, 6.0, 19.4, 4.6);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Minimize => { line(p, &c, 5.0, 12.0, 19.0, 12.0); stroke(g, p, stroke_pen(color, &c)); }
        Icon::Maximize => {
            rect(p, &c, 4.5, 4.5, 15.0, 15.0);
            line(p, &c, 9.0, 12.0, 15.0, 12.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Restore => {
            rect(p, &c, 7.5, 4.5, 12.0, 12.0);
            rect(p, &c, 4.5, 7.5, 12.0, 12.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Close => {
            line(p, &c, 6.0, 6.0, 18.0, 18.0);
            line(p, &c, 18.0, 6.0, 6.0, 18.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::ChevronLeft => {
            line(p, &c, 14.5, 6.0, 9.0, 12.0);
            line(p, &c, 9.0, 12.0, 14.5, 18.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::ChevronRight => {
            line(p, &c, 9.5, 6.0, 15.0, 12.0);
            line(p, &c, 15.0, 12.0, 9.5, 18.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::ChevronDown => {
            line(p, &c, 6.0, 9.5, 12.0, 15.0);
            line(p, &c, 12.0, 15.0, 18.0, 9.5);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Play => {
            line(p, &c, 7.0, 4.8, 19.5, 12.0);
            line(p, &c, 19.5, 12.0, 7.0, 19.2);
            fill(g, p, color);
        }
        Icon::Pause => {
            rect(p, &c, 6.5, 4.5, 3.8, 15.0);
            rect(p, &c, 13.7, 4.5, 3.8, 15.0);
            fill(g, p, color);
        }
        Icon::Prev => {
            line(p, &c, 18.5, 5.0, 7.5, 12.0);
            line(p, &c, 7.5, 12.0, 18.5, 19.0);
            line(p, &c, 5.0, 5.0, 5.0, 19.0);
            fill(g, p, color);
        }
        Icon::Next => {
            line(p, &c, 5.5, 5.0, 16.5, 12.0);
            line(p, &c, 16.5, 12.0, 5.5, 19.0);
            line(p, &c, 19.0, 5.0, 19.0, 19.0);
            fill(g, p, color);
        }
        Icon::Volume => {
            line(p, &c, 11.0, 5.0, 6.5, 9.0);
            line(p, &c, 6.5, 9.0, 3.0, 9.0);
            line(p, &c, 3.0, 9.0, 3.0, 15.0);
            line(p, &c, 3.0, 15.0, 6.5, 15.0);
            line(p, &c, 6.5, 15.0, 11.0, 19.0);
            line(p, &c, 11.0, 19.0, 11.0, 5.0);
            let (x, y) = c.p(11.0, 9.2);
            GdipAddPathArc(p, x, y, c.d(8.0), c.d(5.6), -60.0, 120.0);
            let (x2, y2) = c.p(11.0, 6.4);
            GdipAddPathArc(p, x2, y2, c.d(14.0), c.d(11.2), -60.0, 120.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Mute => {
            line(p, &c, 11.0, 5.0, 6.5, 9.0);
            line(p, &c, 6.5, 9.0, 3.0, 9.0);
            line(p, &c, 3.0, 9.0, 3.0, 15.0);
            line(p, &c, 3.0, 15.0, 6.5, 15.0);
            line(p, &c, 6.5, 15.0, 11.0, 19.0);
            line(p, &c, 11.0, 19.0, 11.0, 5.0);
            line(p, &c, 15.0, 9.0, 20.0, 15.0);
            line(p, &c, 20.0, 9.0, 15.0, 15.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::RepeatAll | Icon::RepeatOne | Icon::Loop => {
            // 与设计稿一致：顶部/底部两条带箭头的圆角回路
            line(p, &c, 16.5, 2.5, 20.5, 6.5);
            line(p, &c, 20.5, 6.5, 16.5, 10.5);
            line(p, &c, 3.5, 11.5, 3.5, 10.5);
            let (x, y) = c.p(3.5, 6.5);
            GdipAddPathArc(p, x, y, c.d(8.0), c.d(8.0), 180.0, 90.0);
            line(p, &c, 7.5, 6.5, 20.5, 6.5);
            line(p, &c, 7.5, 21.5, 3.5, 17.5);
            line(p, &c, 3.5, 17.5, 7.5, 13.5);
            line(p, &c, 20.5, 12.5, 20.5, 13.5);
            let (x2, y2) = c.p(12.5, 9.5);
            GdipAddPathArc(p, x2, y2, c.d(8.0), c.d(8.0), 0.0, 90.0);
            line(p, &c, 16.5, 17.5, 3.5, 17.5);
            if icon == Icon::RepeatOne {
                line(p, &c, 11.5, 10.5, 13.0, 9.5);
                line(p, &c, 13.0, 9.5, 13.0, 14.5);
            }
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Shuffle => {
            line(p, &c, 16.0, 3.5, 20.5, 3.5);
            line(p, &c, 20.5, 3.5, 20.5, 8.0);
            line(p, &c, 3.5, 20.5, 20.0, 4.0);
            line(p, &c, 20.5, 16.0, 20.5, 20.5);
            line(p, &c, 20.5, 20.5, 16.0, 20.5);
            line(p, &c, 14.5, 14.5, 20.0, 20.0);
            line(p, &c, 3.5, 3.5, 9.5, 9.5);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Plus => {
            line(p, &c, 12.0, 5.0, 12.0, 19.0);
            line(p, &c, 5.0, 12.0, 19.0, 12.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Check => {
            line(p, &c, 4.5, 12.5, 9.5, 17.5);
            line(p, &c, 9.5, 17.5, 19.5, 6.5);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Trash => {
            line(p, &c, 4.5, 6.5, 19.5, 6.5);
            line(p, &c, 9.5, 6.5, 9.5, 4.8);
            line(p, &c, 9.5, 4.8, 14.5, 4.8);
            line(p, &c, 14.5, 4.8, 14.5, 6.5);
            line(p, &c, 6.5, 6.5, 7.4, 19.0);
            line(p, &c, 7.4, 19.0, 16.6, 19.0);
            line(p, &c, 16.6, 19.0, 17.5, 6.5);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Grid => {
            rect(p, &c, 4.0, 4.0, 7.0, 7.0);
            rect(p, &c, 13.0, 4.0, 7.0, 7.0);
            rect(p, &c, 4.0, 13.0, 7.0, 7.0);
            rect(p, &c, 13.0, 13.0, 7.0, 7.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::List => {
            line(p, &c, 9.0, 6.0, 20.0, 6.0);
            line(p, &c, 9.0, 12.0, 20.0, 12.0);
            line(p, &c, 9.0, 18.0, 20.0, 18.0);
            ellipse(p, &c, 4.5, 6.0, 0.9, 0.9);
            ellipse(p, &c, 4.5, 12.0, 0.9, 0.9);
            ellipse(p, &c, 4.5, 18.0, 0.9, 0.9);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Drag => {
            for (x, y) in [(9.0, 6.0), (15.0, 6.0), (9.0, 12.0), (15.0, 12.0), (9.0, 18.0), (15.0, 18.0)] {
                ellipse(p, &c, x, y, 1.3, 1.3);
            }
            fill(g, p, color);
        }
        Icon::Locate => {
            ellipse(p, &c, 12.0, 12.0, 3.2, 3.2);
            ellipse(p, &c, 12.0, 12.0, 8.0, 8.0);
            line(p, &c, 12.0, 1.5, 12.0, 4.5);
            line(p, &c, 12.0, 19.5, 12.0, 22.5);
            line(p, &c, 1.5, 12.0, 4.5, 12.0);
            line(p, &c, 19.5, 12.0, 22.5, 12.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Wave => {
            line(p, &c, 3.0, 12.0, 5.5, 12.0);
            line(p, &c, 8.0, 6.5, 8.0, 17.5);
            line(p, &c, 12.5, 3.5, 12.5, 20.5);
            line(p, &c, 17.0, 8.0, 17.0, 16.0);
            line(p, &c, 19.0, 12.0, 21.0, 12.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Info => {
            ellipse(p, &c, 12.0, 12.0, 8.5, 8.5);
            line(p, &c, 12.0, 11.0, 12.0, 16.5);
            ellipse(p, &c, 12.0, 7.8, 0.6, 0.6);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Headphone => {
            let (x, y) = c.p(4.0, 4.0);
            GdipAddPathArc(p, x, y, c.d(16.0), c.d(16.0), 180.0, 180.0);
            rect(p, &c, 2.5, 13.5, 5.0, 7.0);
            rect(p, &c, 16.5, 13.5, 5.0, 7.0);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Palette => {
            ellipse(p, &c, 12.0, 12.0, 9.0, 9.0);
            for (x, y) in [(7.5, 12.0), (9.5, 8.0), (14.0, 7.5)] {
                ellipse(p, &c, x, y, 1.0, 1.0);
            }
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::Expand => {
            line(p, &c, 8.5, 3.5, 3.5, 3.5);
            line(p, &c, 3.5, 3.5, 3.5, 8.5);
            line(p, &c, 15.5, 3.5, 20.5, 3.5);
            line(p, &c, 20.5, 3.5, 20.5, 8.5);
            line(p, &c, 8.5, 20.5, 3.5, 20.5);
            line(p, &c, 3.5, 20.5, 3.5, 15.5);
            line(p, &c, 15.5, 20.5, 20.5, 20.5);
            line(p, &c, 20.5, 20.5, 20.5, 15.5);
            stroke(g, p, stroke_pen(color, &c));
        }
        Icon::More => {
            ellipse(p, &c, 5.5, 12.0, 1.3, 1.3);
            ellipse(p, &c, 12.0, 12.0, 1.3, 1.3);
            ellipse(p, &c, 18.5, 12.0, 1.3, 1.3);
            fill(g, p, color);
        }
    }
    GdipDeletePath(p);
}
