//! 全局快捷键：Win32 `RegisterHotKey`（不引入外部 crate）。
//!
//! 配置里保存字符串（如 `Ctrl+Alt+Space`），启动/修改后统一在
//! `frame_proc` 的 `WM_HOTKEY` 里转成动作标记，由 `tray` 的 Notice 唤醒主循环执行。
use std::sync::atomic::{AtomicU8, Ordering};

use winapi::shared::windef::HWND;
use winapi::um::winuser::{RegisterHotKey, UnregisterHotKey};

use crate::config::Config;

pub(crate) const ACTION_COUNT: usize = 7;
pub(crate) const LABELS: [&str; ACTION_COUNT] =
    ["播放 / 暂停", "上一首", "下一首", "快退 5 秒", "快进 5 秒", "音量加", "音量减"];

const ID_BASE: i32 = 0x5200;
pub(crate) const NONE: u8 = 0xFF;
static PENDING: AtomicU8 = AtomicU8::new(NONE);

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;

pub(crate) fn binding_of(cfg: &Config, action: usize) -> String {
    cfg.hotkeys.iter()
        .find(|h| h.action as usize == action)
        .map(|h| h.binding.clone())
        .unwrap_or_default()
}

pub(crate) fn set_binding(cfg: &mut Config, action: usize, binding: &str) -> Result<(), &'static str> {
    let binding = binding.trim();
    if binding.is_empty() {
        cfg.hotkeys.retain(|h| h.action as usize != action);
        return Ok(());
    }
    let norm = normalize(binding).ok_or("无法识别这个按键组合")?;
    if let Some(other) = cfg.hotkeys.iter().find(|h| {
        h.action as usize != action
            && !h.binding.is_empty()
            && normalize(&h.binding).as_deref() == Some(norm.as_str())
    }) {
        return Err(match other.action as usize {
            0 => "该快捷键已被「播放 / 暂停」占用",
            1 => "该快捷键已被「上一首」占用",
            2 => "该快捷键已被「下一首」占用",
            3 => "该快捷键已被「快退」占用",
            4 => "该快捷键已被「快进」占用",
            5 => "该快捷键已被「音量加」占用",
            _ => "该快捷键已被「音量减」占用",
        });
    }
    if let Some(h) = cfg.hotkeys.iter_mut().find(|h| h.action as usize == action) {
        h.binding = norm;
    } else {
        cfg.hotkeys.push(crate::config::HotkeyCfg { action: action as u8, binding: norm });
    }
    Ok(())
}

fn mods_of(raw: &str) -> Option<u32> {
    let mut mods = 0u32;
    for part in raw.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            _ => {}
        }
    }
    (mods != 0).then_some(mods)
}

/// 解析绑定字符串为 (mods, vk)。必须至少包含一个修饰键。
pub(crate) fn parse(binding: &str) -> Option<(u32, u32)> {
    let tokens: Vec<&str> = binding.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    let key = tokens.last().copied()?;
    let mods = mods_of(binding)?;
    let vk = vk_from_name(key)?;
    Some((mods, vk))
}

pub(crate) fn normalize(binding: &str) -> Option<String> {
    let (mods, vk) = parse(binding)?;
    let mut out: Vec<String> = Vec::new();
    if mods & MOD_CONTROL != 0 { out.push("Ctrl".into()); }
    if mods & MOD_ALT != 0 { out.push("Alt".into()); }
    if mods & MOD_SHIFT != 0 { out.push("Shift".into()); }
    if mods & MOD_WIN != 0 { out.push("Win".into()); }
    out.push(vk_name(vk)?);
    Some(out.join("+"))
}

pub(crate) fn vk_from_name(name: &str) -> Option<u32> {
    let up = name.trim().to_ascii_uppercase();
    Some(match up.as_str() {
        "SPACE" => 0x20,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "ENTER" | "RETURN" => 0x0D,
        "TAB" => 0x09,
        "ESC" | "ESCAPE" => 0x1B,
        "HOME" => 0x24,
        "END" => 0x23,
        "PGUP" | "PAGEUP" => 0x21,
        "PGDN" | "PAGEDOWN" => 0x22,
        "INS" | "INSERT" => 0x2D,
        "DEL" | "DELETE" => 0x2E,
        "MEDIA_PLAY_PAUSE" => 0xB3,
        "MEDIA_PREV" => 0xB1,
        "MEDIA_NEXT" => 0xB0,
        "MEDIA_STOP" => 0xB2,
        s if s.len() == 1 => {
            let c = s.as_bytes()[0];
            if c.is_ascii_uppercase() || c.is_ascii_digit() { c as u32 } else { return None; }
        }
        s if s.starts_with('F') => {
            let n: u32 = s[1..].parse().ok()?;
            if (1..=24).contains(&n) { 0x70 + n - 1 } else { return None; }
        }
        _ => return None,
    })
}

pub(crate) fn vk_name(vk: u32) -> Option<String> {
    Some(match vk {
        0x20 => "Space".to_string(),
        0x25 => "Left".to_string(),
        0x26 => "Up".to_string(),
        0x27 => "Right".to_string(),
        0x28 => "Down".to_string(),
        0x0D => "Enter".to_string(),
        0x09 => "Tab".to_string(),
        0x1B => "Esc".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x2D => "Insert".to_string(),
        0x2E => "Delete".to_string(),
        0xB3 => "Media_Play_Pause".to_string(),
        0xB1 => "Media_Prev".to_string(),
        0xB0 => "Media_Next".to_string(),
        0xB2 => "Media_Stop".to_string(),
        c if (0x30..=0x39).contains(&c) || (0x41..=0x5A).contains(&c) => {
            (c as u8 as char).to_string()
        }
        c if (0x70..=0x87).contains(&c) => format!("F{}", c - 0x70 + 1),
        _ => return None,
    })
}

/// 把录制时 `EventData::on_key()` 的值转成虚拟键码（处理 Ctrl+字母的控制字符）。
pub(crate) fn vk_from_on_key(raw: u32) -> Option<u32> {
    if (1..=26).contains(&raw) {
        return Some(0x40 + raw);
    }
    if raw >= 0x20 && vk_name(raw).is_some() {
        return Some(raw);
    }
    None
}

/// 重新注册全部全局热键。失败项直接跳过（不影响其它动作）。
pub(crate) unsafe fn register_all(hwnd: HWND, cfg: &Config) {
    if hwnd.is_null() { return; }
    for a in 0..ACTION_COUNT {
        UnregisterHotKey(hwnd, ID_BASE + a as i32);
    }
    for a in 0..ACTION_COUNT {
        let b = binding_of(cfg, a);
        if let Some((mods, vk)) = parse(&b) {
            RegisterHotKey(hwnd, ID_BASE + a as i32, mods | MOD_NOREPEAT, vk);
        }
    }
}

pub(crate) unsafe fn unregister_all(hwnd: HWND) {
    if hwnd.is_null() { return; }
    for a in 0..ACTION_COUNT {
        UnregisterHotKey(hwnd, ID_BASE + a as i32);
    }
}

/// 窗口过程收到 WM_HOTKEY 时调用；`id` 是 wParam。
pub(crate) fn on_hotkey(id: usize) -> bool {
    let idx = id as i32 - ID_BASE;
    if (0..ACTION_COUNT as i32).contains(&idx) {
        PENDING.store(idx as u8, Ordering::Relaxed);
        true
    } else {
        false
    }
}

pub(crate) fn take_pending() -> Option<u8> {
    match PENDING.swap(NONE, Ordering::AcqRel) {
        NONE => None,
        a => Some(a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_normalize_bindings() {
        assert_eq!(parse("Ctrl+Alt+Space"), Some((MOD_CONTROL | MOD_ALT, 0x20)));
        assert_eq!(normalize("alt+ctrl+left").as_deref(), Some("Ctrl+Alt+Left"));
        assert_eq!(normalize("Ctrl+Shift+K").as_deref(), Some("Ctrl+Shift+K"));
        assert!(parse("Space").is_none());
        assert!(normalize("Ctrl+Alt+Nope").is_none());
    }

    #[test]
    fn conflicts_are_rejected() {
        let mut cfg = Config::default();
        assert!(set_binding(&mut cfg, 3, "Ctrl+Alt+Space").is_err());
        assert!(set_binding(&mut cfg, 3, "Ctrl+Alt+K").is_ok());
        assert!(set_binding(&mut cfg, 4, "ctrl+alt+k").is_err());
    }
}
