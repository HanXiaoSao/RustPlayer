//! 输入事件处理：每个子模块对应一类「用户做了什么」。
//!
//! 窗口过程（`window_proc`）只翻译消息，真正改状态的是这里。
//! 拆开的目的：改点击逻辑时不必在 1800 行的事件闭包里找位置。

pub(crate) mod click;
pub(crate) mod keys;
pub(crate) mod motion;
pub(crate) mod press;
pub(crate) mod slider;
