//! 图标码位表：**只在这里出现魔法字符**。
//!
//! Win11 的 "Segoe Fluent Icons" 与 Win10 的 "Segoe MDL2 Assets" 在这些码位上
//! 是共通的；`gfx::draw_icon` 负责选字体与降级，调用点只引用语义常量。
// 顶部控制
pub(crate) const CLOSE: char = '\u{E8BB}';
pub(crate) const MINIMIZE: char = '\u{E921}';
pub(crate) const MAXIMIZE: char = '\u{E922}';
pub(crate) const RESTORE: char = '\u{E923}';
pub(crate) const SETTINGS: char = '\u{E713}';
pub(crate) const THEME_DARK: char = '\u{E708}'; // 月亮
pub(crate) const THEME_LIGHT: char = '\u{E706}'; // 太阳
pub(crate) const SEARCH: char = '\u{E721}';

// 侧边栏
pub(crate) const LIBRARY: char = '\u{E8F1}';
pub(crate) const PLAYLIST: char = '\u{E8FD}';

// 底栏
pub(crate) const PLAY: char = '\u{E768}';
pub(crate) const PAUSE: char = '\u{E769}';
pub(crate) const PREV: char = '\u{E892}';
pub(crate) const NEXT: char = '\u{E893}';
pub(crate) const VOLUME: char = '\u{E767}';
pub(crate) const MUTE: char = '\u{E74F}';

// 通用
pub(crate) const CHEVRON_DOWN: char = '\u{E70D}';
pub(crate) const CHEVRON_LEFT: char = '\u{E76B}';
pub(crate) const REPEAT_ALL: char = '\u{E8EE}';
pub(crate) const REPEAT_ONE: char = '\u{E8ED}';
pub(crate) const SHUFFLE: char = '\u{E8B1}';
