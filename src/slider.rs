//! 滑块抽象：音量轨、底栏进度条、沉浸页进度条共用同一套轨道几何与命中判定。
//!
//! 几何全部来自 `Layout` 的同名函数，与绘制同源；交互主流程在 `event::slider`。
use crate::layout::Layout;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SliderKind {
    Volume,
    Progress,
    ImmersiveProgress,
}

impl SliderKind {
    pub(crate) const ALL: [SliderKind; 3] = [
        SliderKind::Volume,
        SliderKind::Progress,
        SliderKind::ImmersiveProgress,
    ];

    /// 轨道矩形 `(x, y, w, h)`，与绘制共用 `Layout` 出口。
    pub(crate) fn track(self, l: &Layout) -> (f32, f32, f32, f32) {
        match self {
            SliderKind::Volume => l.volume(true),
            SliderKind::Progress => l.progress(),
            SliderKind::ImmersiveProgress => l.imm_progress(),
        }
    }

    /// 指针 x 映射到 0..1。
    pub(crate) fn fraction(self, l: &Layout, x: f32) -> f32 {
        let (tx, _, tw, _) = self.track(l);
        if tw > 1.0 {
            ((x - tx) / tw).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// 轨道上下各留 12px、左右各留 8px 的命中带（与绘制悬停加粗范围一致）。
    pub(crate) fn hit(self, l: &Layout, x: f32, y: f32) -> bool {
        let (tx, ty, tw, th) = self.track(l);
        tw > 1.0
            && x >= tx - 8.0
            && x <= tx + tw + 8.0
            && y >= ty - 12.0
            && y <= ty + th + 12.0
    }

    /// 当前界面状态下是否可交互：进度需要选中曲目；底栏控件在沉浸页/设置页不生效。
    pub(crate) fn enabled(self, s: &crate::state::State) -> bool {
        match self {
            SliderKind::Volume | SliderKind::Progress => {
                !s.immersive && s.view != crate::state::View::Settings
                    && (self == SliderKind::Volume || s.current.is_some())
            }
            SliderKind::ImmersiveProgress => s.immersive && s.current.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Layout;

    #[test]
    fn fraction_and_hit_follow_layout_track() {
        let l = Layout::new(1200.0, 800.0);
        for kind in SliderKind::ALL {
            let (tx, ty, tw, th) = kind.track(&l);
            assert!(tw > 1.0, "{kind:?} track width");
            assert_eq!(kind.fraction(&l, tx), 0.0);
            assert_eq!(kind.fraction(&l, tx + tw), 1.0);
            assert_eq!(kind.fraction(&l, tx - 100.0), 0.0);
            assert_eq!(kind.fraction(&l, tx + tw + 100.0), 1.0);
            assert!(kind.hit(&l, tx + tw * 0.5, ty + th * 0.5));
            assert!(!kind.hit(&l, tx + tw * 0.5, ty + th * 0.5 + 40.0));
        }
    }

    #[test]
    fn immersive_progress_has_its_own_track() {
        let l = Layout::new(1200.0, 800.0);
        assert_ne!(
            SliderKind::Progress.track(&l),
            SliderKind::ImmersiveProgress.track(&l)
        );
    }
}
