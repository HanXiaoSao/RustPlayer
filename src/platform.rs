//! Windows 平台绑定：DWM 外框、进程节能节流、DPI、窗口图标、崩溃落盘。
//!
//! 这里只做"和操作系统打交道"的事，不碰业务、不碰绘制。`main.rs` 只负责
//! 窗口创建与消息循环，把这些一次性系统调用留在这里，入口文件才不会越堆越厚。
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use winapi::ctypes::c_void;
use winapi::shared::windef::HWND;
use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use winapi::um::processthreadsapi::GetCurrentProcess;
use winapi::um::winuser::{
    GetSystemMetrics, LoadImageW, SendMessageW, SetClassLongPtrW, SM_CXICON, SM_CXSMICON,
    SM_CYICON, SM_CYSMICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, WM_SETICON,
    GCLP_HICON, GCLP_HICONSM,
};

use crate::app::wide;
use crate::config;

// 进程级节能节流（EcoQoS）只有 Win11 认；winapi 0.3 没导出这个类，这里按文档补一条绑定。
#[link(name = "kernel32")]
extern "system" {
    fn SetProcessInformation(h: *mut c_void, class: u32, info: *mut c_void, size: u32) -> i32;
}

/// Win11 系统圆角是否生效（决定客户区外框描边的圆角半径）。
static FRAME_ROUNDED: AtomicBool = AtomicBool::new(false);
/// 设置项：是否启用窗口圆角（false 时强制直角）
static ROUND_ENABLED: AtomicBool = AtomicBool::new(true);

pub(crate) fn set_round_enabled(enabled: bool) {
    ROUND_ENABLED.store(enabled, Ordering::Relaxed);
}

pub(crate) unsafe fn set_dwm_border(hwnd: HWND) {
    FRAME_ROUNDED.store(false, Ordering::Relaxed);
    let dwm = LoadLibraryW(wide("dwmapi.dll").as_ptr());
    if dwm.is_null() {
        return;
    }
    let p = GetProcAddress(dwm, c"DwmSetWindowAttribute".as_ptr());
    if p.is_null() {
        return;
    }
    let set_attr: unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32 =
        std::mem::transmute(p);
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;
    const DWMWCP_DONOTROUND: u32 = 1;
    let corner = if ROUND_ENABLED.load(Ordering::Relaxed) { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let ok = set_attr(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE,
                      &corner as *const u32 as *const c_void, 4) == 0;
    FRAME_ROUNDED.store(ok && ROUND_ENABLED.load(Ordering::Relaxed), Ordering::Relaxed);
}

/// 当前窗口外轮廓的圆角半径（Win11 系统圆角 8px；Win10 直角 0）。
pub(crate) fn frame_corner_radius() -> f32 {
    if FRAME_ROUNDED.load(Ordering::Relaxed) { 8.0 } else { 0.0 }
}

/// 读取 Windows 系统浅色/深色偏好：`Some(true)` = 系统深色。
/// 读取 `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`。
pub(crate) fn system_prefers_dark() -> Option<bool> {
    type RegGetValueWFn = unsafe extern "system" fn(
        isize, *const u16, *const u16, u32, *mut u32, *mut c_void, *mut u32,
    ) -> i32;
    unsafe {
        let adv = LoadLibraryW(wide("advapi32.dll").as_ptr());
        if adv.is_null() { return None; }
        let p = GetProcAddress(adv, c"RegGetValueW".as_ptr());
        if p.is_null() { return None; }
        let get: RegGetValueWFn = std::mem::transmute(p);
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let value = wide("AppsUseLightTheme");
        let mut data: u32 = 1;
        let mut size = 4u32;
        let hkcu: isize = 0x8000_0001u32 as i32 as isize;
        // RRF_RT_REG_DWORD = 0x00000010
        let rc = get(hkcu, key.as_ptr(), value.as_ptr(), 0x10, ptr::null_mut(),
                     &mut data as *mut u32 as *mut c_void, &mut size);
        if rc == 0 { Some(data == 0) } else { None }
    }
}

/// 关闭 Windows 11 的后台节能节流（EcoQoS）。
///
/// 托盘播放时进程在后台，系统会把它降频；cpal 的输出线程一旦被拖延就是欠载/爆音。
/// `ControlMask = EXECUTION_SPEED` + `StateMask = 0` 表示"不要限制执行速度"。
/// Win10 没有这个信息类，调用直接失败，忽略即可。
pub(crate) unsafe fn disable_power_throttling() {
    #[repr(C)]
    struct ThrottlingState {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }
    const PROCESS_POWER_THROTTLING_CURRENT_VERSION: u32 = 1;
    const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;
    const PROCESS_POWER_THROTTLING_CLASS: u32 = 4;
    let mut st = ThrottlingState {
        version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        control_mask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        state_mask: 0,
    };
    SetProcessInformation(GetCurrentProcess(), PROCESS_POWER_THROTTLING_CLASS,
                          &mut st as *mut _ as *mut c_void,
                          std::mem::size_of::<ThrottlingState>() as u32);
}

/// Resource id assigned by build.rs (`1 ICON "assets/icon.ico"`).
const ICON_RESOURCE_ID: usize = 1;

/// Attach the embedded icon as ICON_BIG (taskbar, Alt-Tab) and ICON_SMALL
/// (title bar). Asking LoadImageW for the exact system-metric size makes
/// Windows pick the matching image out of the multi-resolution .ico instead of
/// rescaling a single bitmap, which is what keeps 16 px crisp.
pub(crate) unsafe fn install_window_icon(hwnd: HWND) {
    let hinst = GetModuleHandleW(ptr::null());
    if hinst.is_null() { return; }
    let name = ICON_RESOURCE_ID as *const u16; // MAKEINTRESOURCEW(1)
    let big = LoadImageW(hinst, name, IMAGE_ICON, GetSystemMetrics(SM_CXICON),
        GetSystemMetrics(SM_CYICON), LR_DEFAULTCOLOR);
    let small = LoadImageW(hinst, name, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR);
    // Handles stay alive for the whole process; Windows does not copy them.
    if !big.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
        SetClassLongPtrW(hwnd, GCLP_HICON, big as isize);
    }
    if !small.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        SetClassLongPtrW(hwnd, GCLP_HICONSM, small as isize);
    }
}

/// 声明进程支持高分屏，否则 Windows 会先把窗口渲染到低分辨率位图再拉伸，
/// 文字/图标/封面全部发糊。Per-Monitor V2 是本进程级的一次性设置；老系统
/// 没有该导出时退回 Win8.1 的 SetProcessDPIAware。动态取符号，不加 Cargo feature。
pub(crate) unsafe fn enable_dpi_awareness() {
    let user32 = LoadLibraryW(wide("user32.dll").as_ptr());
    if user32.is_null() {
        return;
    }
    let p = GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr());
    if !p.is_null() {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = ((DPI_AWARENESS)-4)
        let set_ctx: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(p);
        if set_ctx(-4) != 0 {
            return;
        }
    }
    let p = GetProcAddress(user32, c"SetProcessDPIAware".as_ptr());
    if !p.is_null() {
        let set: unsafe extern "system" fn() -> i32 = std::mem::transmute(p);
        set();
    }
}

/// 崩溃落盘：把 panic 信息与 backtrace 追加到 `%APPDATA%/RustPlayer/crash.log`。
///
/// 自绘窗口崩在 USER32/GDI 里时，控制台什么都没有（上次 0xC000041D 只能靠猜）。
/// hook 内部一律 `let _ =`，绝不能在崩溃路径上再 panic。
pub(crate) fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write as _;
        let dir = config::Config::dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("crash.log");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let loc = info.location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "?".to_string());
        let body = format!(
            "==== {stamp} @ {loc} ====\n{msg}\nthread: {th:?}\n\n{bt}\n\n",
            msg = info.payload().downcast_ref::<&str>().copied()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "<非字符串 panic>".to_string()),
            th = std::thread::current().name().unwrap_or("main"),
            bt = std::backtrace::Backtrace::force_capture(),
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(body.as_bytes());
        }
    }));
}
