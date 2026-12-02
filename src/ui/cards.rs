//! 宫格卡片的唯一绘制出口：封面 + 标题 + 歌手 + 正在播放点 + 悬停播放键。
//!
//! 数据源由 `GridKind` 决定（歌曲卡 / 专辑卡），调用方只负责算位置与文字；
//! 卡片长相全部在这里定义，改一次即全局生效。
use winapi::ctypes::c_void;
use winapi::shared::windef::HDC;
use crate::render::cover::Cover;
use crate::render::elevate::{elevate, Level};
use crate::render::gfx::{cover_placeholder, COVER_RADIUS, ellipsize, fill_round, glyph_play, text};
use crate::theme::{c_mute, c_text, c_text2, g_accent, ga, hov, th};

/// 一张卡片的全部可变信息。位置与尺寸由 `State::grid_card_x/y` 与本帧滚动量算出，
/// 文字由调用方按 `GridKind` 取好，卡片自己不再读 `State`。
pub(crate) struct Card<'a> {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) label: &'a str,
    pub(crate) sub: &'a str,
    pub(crate) cover: Option<&'a Cover>,
    pub(crate) playing: bool,
    pub(crate) hover: bool,
    pub(crate) pressed: bool,
    /// 滚动动画期间跳过阴影（每张卡 8 次贴图，一屏 20 张是滚动时最大的单项开销）
    pub(crate) anim: bool,
    /// 悬停缩放系数（1.0 = 常态，1.025 = 悬停）。围绕卡片原中心放大
    pub(crate) scale: f32,
}

pub(crate) unsafe fn card(g: *mut c_void, hdc: HDC, c: &Card) {
    // 围绕原中心缩放：封面放大而卡片锚点不动，视觉上"浮起"而不是"挤开邻居"
    let sc = c.scale.clamp(1.0, 1.06);
    let cw = c.w * sc;
    let x = c.x + (c.w - cw) * 0.5;
    let y = c.y + (c.w - cw) * 0.5;

    // 阴影先画，hover 光晕再盖上去，避免光晕被阴影压出一块硬边
    if !c.anim {
        elevate(g, x, y, cw, cw, COVER_RADIUS, Level::Card);
    }
    if c.hover {
        // 光晕减到六成：原来 12% 在深色底上过亮，卡片会被一圈灰雾框住
        fill_round(g, x - 6.0, y - 6.0, cw + 12.0, cw + 12.0, 16.0, hov(th().chip_a * 6 / 10));
    }
    if let Some(cv) = c.cover {
        cv.paint(g, x, y, cw, COVER_RADIUS);
    } else {
        // 宫格没有封面时同样给占位卡：灰底圆点在大尺寸卡片上尤其空
        cover_placeholder(g, hdc, x, y, cw, COVER_RADIUS, c.label);
    }

    // 标题右侧给"正在播放"的小圆点留位，避免盖住最后一个字
    let tw = (cw - if c.playing { 14.0 } else { 0.0 }) as i32;
    let name = ellipsize(hdc, c.label, 13, 500, tw);
    text(hdc, &name, x as i32, (y + cw + 10.0) as i32,
         if c.hover || c.playing { c_text() } else { c_text2() }, 13, 500);
    let artist = ellipsize(hdc, c.sub, 11, 400, cw as i32);
    text(hdc, &artist, x as i32, (y + cw + 28.0) as i32, c_mute(), 11, 400);
    if c.playing {
        fill_round(g, x + cw - 9.0, y + cw + 14.0, 6.0, 6.0, 3.0, g_accent());
    }

    // hover 时的圆形播放键：让"点一下就播"在视觉上成立
    if c.hover {
        let r = 17.0;
        let (bcx, bcy) = (x + cw - r - 8.0, y + cw - r - 8.0);
        elevate(g, bcx - r, bcy - r, r * 2.0, r * 2.0, r, Level::Card);
        fill_round(g, bcx - r, bcy - r, r * 2.0, r * 2.0, r,
                   if c.pressed { ga(200, th().accent) } else { g_accent() });
        glyph_play(g, bcx + 1.5, bcy, 12.0, ga(255, th().on_accent));
    }
}
