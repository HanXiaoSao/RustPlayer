//! 中文首字母：不引第三方拼音库，也不新增 Cargo feature。
//!
//! 思路：把首字符按系统 ANSI 代码页（简体中文 = 936）折成两字节，一级汉字
//! `0xB0A1..=0xD7F9` 在 GB2312 里正好按拼音排序，于是 23 个区间起点就能 O(1)
//! 查出 A–Z。整张表 92 字节，运行时零分配。
//!
//! `WideCharToMultiByte` 用 GetProcAddress 现取（kernel32 必然导出），这样
//! Cargo.toml 不必为 winapi 打开 `stringapiset` feature；取的地址缓存在原子量里，
//! 每帧对全表求首字母也只有一次真正的符号查找。

use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress};

/// 0 = 未解析，`usize::MAX` = 解析过但失败（不再重试）
static WC2MB: AtomicUsize = AtomicUsize::new(0);

/// 明确用 936（GBK）而不是 CP_ACP：开了「Beta: 使用 UTF-8 作为系统区域设置」
/// 的机器上 CP_ACP = 65001，汉字会变成 3 字节，一级汉字表就全废了。
const CP_GB: u32 = 936;

/// Win32: UINT, DWORD, LPCWSTR, int, LPSTR, int, LPCSTR, LPBOOL —— 一共 8 个参数
type WideCharToMultiByteFn = unsafe extern "system" fn(
    u32, u32, *const u16, i32, *mut u8, i32, *const u8, *mut i32,
) -> i32;

/// 一级汉字按拼音排序时的 23 个起始码位（GB2312 区位拼成的 u16）。
const BOUNDS: [(u16, u8); 23] = [
    (0xB0A1, b'A'), (0xB0C5, b'B'), (0xB2C1, b'C'), (0xB4EE, b'D'),
    (0xB6EA, b'E'), (0xB7A2, b'F'), (0xB8C1, b'G'), (0xB9FE, b'H'),
    (0xBBF7, b'J'), (0xBFA6, b'K'), (0xC0AC, b'L'), (0xC2E8, b'M'),
    (0xC4C3, b'N'), (0xC5B6, b'O'), (0xC5BE, b'P'), (0xC6DA, b'Q'),
    (0xC8BB, b'R'), (0xC8F6, b'S'), (0xCBFA, b'T'), (0xCDDA, b'W'),
    (0xCEF4, b'X'), (0xD1B9, b'Y'), (0xD4D1, b'Z'),
];

unsafe fn resolver() -> Option<WideCharToMultiByteFn> {
    let cached = WC2MB.load(Ordering::Relaxed);
    if cached == usize::MAX {
        return None;
    }
    if cached != 0 {
        return Some(std::mem::transmute::<usize, WideCharToMultiByteFn>(cached));
    }
    let module: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
    let symbol = b"WideCharToMultiByte\0";
    let h = GetModuleHandleW(module.as_ptr());
    if h.is_null() {
        WC2MB.store(usize::MAX, Ordering::Relaxed);
        return None;
    }
    // winapi 0.3 的 FARPROC 是裸指针（不是 Option），空指针即查找失败
    let addr = GetProcAddress(h, symbol.as_ptr() as *const i8) as usize;
    if addr == 0 {
        WC2MB.store(usize::MAX, Ordering::Relaxed);
        return None;
    }
    WC2MB.store(addr, Ordering::Relaxed);
    Some(std::mem::transmute::<usize, WideCharToMultiByteFn>(addr))
}

/// 一个汉字的拼音首字母；不是汉字、或系统给不出 GB 码时返回 `'#'`。
/// 多音字（重、长、行）按常用读音走，对索引栏足够。
pub(crate) fn initial_of(c: char) -> char {
    let cp = c as u32;
    if cp > 0xFFFF {
        return '#';
    }
    let mut buf = [0u8; 4];
    let n = unsafe {
        let Some(f) = resolver() else { return '#' };
        // 小端：u32 的低半字就是这个 BMP 字符
        f(CP_GB, 0, &cp as *const u32 as *const u16, 1,
          buf.as_mut_ptr(), buf.len() as i32,
          ptr::null(), ptr::null_mut())
    };
    if n != 2 {
        return '#';
    }
    let code = ((buf[0] as u16) << 8) | (buf[1] as u16);
    if !(0xB0A1..=0xD7F9).contains(&code) {
        return '#';
    }
    let mut out = '#';
    for &(start, letter) in BOUNDS.iter() {
        if code >= start {
            out = letter as char;
        } else {
            break;
        }
    }
    out
}
