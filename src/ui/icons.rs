//! 图标：只保存 `Icon` 语义枚举与系统图标字体码位。
//!
//! 实际绘制由 `render::gfx::draw_icon` 完成：GDI 字体绘制，自动探测
//! `Segoe Fluent Icons`（Win11 优先）→ `Segoe MDL2 Assets`（Win10 回退），
//! 并在缺字形时使用 fallback 码位。
//!
//! 码位来源：Microsoft Docs《Segoe MDL2 Assets icons》/《Segoe Fluent Icons font》。
//! 约定：
//! - 每个变体一个 PUA 主码位（0xE000–0xF8FF），可选一个 fallback 码位；
//! - `Queue` = `Playlist`、`Loop` = `RepeatAll` 是明确别名；
//! - 风格与设计稿的线性图标不同，按语义就近选择；
//! - **禁止**在这里手写矢量坐标，新增图标先查微软文档再登记码位。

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

impl Icon {
    /// 主码位（Segoe MDL2 Assets / Segoe Fluent Icons 的共有 PUA 字形）。
    pub(crate) fn glyph(self) -> u16 {
        match self {
            Icon::Home => 0xE80F,
            Icon::Person => 0xE77B,
            Icon::Disc => 0xE93C,
            Icon::Music => 0xE90B,
            Icon::Playlist => 0xE8FD,
            Icon::Queue => 0xE8FD, // 别名：Playlist
            Icon::Folder => 0xE8B7,
            Icon::Search => 0xE721,
            Icon::Gear => 0xE713,
            Icon::Moon => 0xE708,
            Icon::Sun => 0xE706,
            Icon::Minimize => 0xE921,
            Icon::Maximize => 0xE922,
            Icon::Restore => 0xE923,
            Icon::Close => 0xE8BB,
            Icon::ChevronLeft => 0xE76B,
            Icon::ChevronRight => 0xE76C,
            Icon::ChevronDown => 0xE70D,
            Icon::Play => 0xE768,
            Icon::Pause => 0xE769,
            Icon::Prev => 0xE892,
            Icon::Next => 0xE893,
            Icon::Volume => 0xE767,
            Icon::Mute => 0xE74F,
            Icon::RepeatAll => 0xE8EE,
            Icon::RepeatOne => 0xE8ED,
            Icon::Shuffle => 0xE8B1,
            Icon::Plus => 0xE710,
            Icon::Check => 0xE73E,
            Icon::Trash => 0xE74D,
            Icon::Grid => 0xE8A9,
            Icon::List => 0xEA37,
            Icon::Drag => 0xE784,
            Icon::Locate => 0xE81D,
            Icon::Loop => 0xE8EE, // 别名：RepeatAll
            Icon::Wave => 0xE9E9,
            Icon::Info => 0xE946,
            Icon::Headphone => 0xE7F6,
            Icon::Palette => 0xE790,
            Icon::Expand => 0xE740,
            Icon::More => 0xE712,
        }
    }

    /// 备选码位：主码位在当前字体里缺字形时尝试。无备选返回 `None`。
    pub(crate) fn fallback(self) -> Option<u16> {
        match self {
            Icon::Music => Some(0xE8D6),
            Icon::Playlist => Some(0xE728),
            Icon::Queue => Some(0xE728),
            Icon::Folder => Some(0xE8D5),
            Icon::Sun => Some(0xE793),
            Icon::List => Some(0xE8FD),
            Icon::Drag => Some(0xE75E),
            Icon::Locate => Some(0xE707),
            Icon::Headphone => Some(0xE95B),
            Icon::Expand => Some(0xE92D),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 所有变体清单：新增/删除变体时同步这里，防止漏登记码位。
    const ALL: [Icon; 41] = [
        Icon::Home, Icon::Person, Icon::Disc, Icon::Music, Icon::Playlist,
        Icon::Queue, Icon::Folder, Icon::Search, Icon::Gear, Icon::Moon,
        Icon::Sun, Icon::Minimize, Icon::Maximize, Icon::Restore, Icon::Close,
        Icon::ChevronLeft, Icon::ChevronRight, Icon::ChevronDown, Icon::Play,
        Icon::Pause, Icon::Prev, Icon::Next, Icon::Volume, Icon::Mute,
        Icon::RepeatAll, Icon::RepeatOne, Icon::Shuffle, Icon::Plus, Icon::Check,
        Icon::Trash, Icon::Grid, Icon::List, Icon::Drag, Icon::Locate, Icon::Loop,
        Icon::Wave, Icon::Info, Icon::Headphone, Icon::Palette, Icon::Expand,
        Icon::More,
    ];

    #[test]
    fn every_icon_has_a_private_use_glyph() {
        for icon in ALL {
            let g = icon.glyph();
            assert!((0xE000..=0xF8FF).contains(&g), "{icon:?} glyph {g:#06X} not PUA");
            if let Some(f) = icon.fallback() {
                assert!((0xE000..=0xF8FF).contains(&f), "{icon:?} fallback {f:#06X} not PUA");
                assert_ne!(f, g, "{icon:?} fallback equals primary");
            }
        }
    }

    #[test]
    fn primary_glyphs_are_unique_except_declared_aliases() {
        let mut seen: Vec<(Icon, u16)> = Vec::new();
        for icon in ALL {
            let g = icon.glyph();
            if let Some(&(prev, _)) = seen.iter().find(|(_, x)| *x == g) {
                // 允许的别名：Queue=Playlist，Loop=RepeatAll
                let alias = matches!(
                    (icon, prev),
                    (Icon::Queue, Icon::Playlist)
                        | (Icon::Playlist, Icon::Queue)
                        | (Icon::Loop, Icon::RepeatAll)
                        | (Icon::RepeatAll, Icon::Loop)
                );
                assert!(alias, "{icon:?} and {prev:?} share glyph {g:#06X}");
            } else {
                seen.push((icon, g));
            }
        }
    }
}
