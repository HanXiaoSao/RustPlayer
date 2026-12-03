//! 系统托盘 + 媒体键。
//!
//! 媒体键走 `WM_APPCOMMAND`：**不注册全局热键**，因此不会独占键盘、不会影响
//! 其它播放器——代价是只有本窗口在前台（或可见）时才会收到。
//!
//! 托盘回调与 APPCOMMAND 都落在窗口过程里。窗口过程拿不到 `Rc<RefCell<State>>`，
//! 所以这里只把"发生了什么"记进 `PENDING`，再用 nwg 的 `Notice` 唤醒事件循环，
//! 由主循环统一执行——避免为了托盘在窗口过程里塞全局状态。
//!
//! 关闭键的行为也随之改变：**关闭 = 隐藏到托盘**，真正退出走托盘菜单的「退出」。
use native_windows_gui as nwg;
use std::cell::RefCell;
use std::io::Write as _;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use winapi::shared::minwindef::{DWORD, LPARAM, UINT, WPARAM};
use winapi::shared::windef::{HICON, HWND, POINT};
use winapi::um::errhandlingapi::{GetLastError, SetLastError};
use winapi::um::handleapi::CloseHandle;
use winapi::um::libloaderapi::GetModuleHandleW;
use winapi::um::processthreadsapi::OpenProcess;
use winapi::um::winnt::PROCESS_QUERY_INFORMATION;
use winapi::um::shellapi::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use winapi::um::winuser::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics,
    LoadIconW, LoadImageW, PostMessageW, SendMessageW, SetForegroundWindow, ShowWindow,
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetShellWindow, GetWindowThreadProcessId,
    RegisterClassW, RegisterWindowMessageW, TrackPopupMenu, MF_SEPARATOR, MF_STRING, SW_HIDE, SW_RESTORE,
    TPM_NONOTIFY, TPM_RETURNCMD, WM_APP, WM_APPCOMMAND, WM_CLOSE, WM_CONTEXTMENU,
    WM_GETICON, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
    APPCOMMAND_MEDIA_NEXTTRACK, APPCOMMAND_MEDIA_PLAY_PAUSE, APPCOMMAND_MEDIA_PREVIOUSTRACK,
    ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CYICON,
    WNDCLASSW, WS_OVERLAPPED,
};

/// 托盘图标的回调消息
pub(crate) const WM_TRAY: UINT = WM_APP + 1;
/// 最小化 / 关闭时"隐藏到托盘"的自定义消息（与 WM_CLOSE 分开：关闭还要走确认框）
pub(crate) const WM_HIDE_TRAY: UINT = WM_APP + 2;

/// 主循环需要执行的动作
pub(crate) const ACT_PLAY_PAUSE: u8 = 11;
pub(crate) const ACT_PREV: u8 = 12;
pub(crate) const ACT_NEXT: u8 = 13;
pub(crate) const ACT_SHOW: u8 = 14;
pub(crate) const ACT_HIDE: u8 = 15;
pub(crate) const ACT_MENU: u8 = 16;
/// 想隐藏到托盘但托盘不可用：主循环据此降级为迷你窗（不是"什么都不做"）
pub(crate) const ACT_HIDE_FAILED: u8 = 17;

/// 托盘菜单命令
pub(crate) const MENU_SHOW: u32 = 41;
pub(crate) const MENU_PLAY_PAUSE: u32 = 42;
pub(crate) const MENU_PREV: u32 = 43;
pub(crate) const MENU_NEXT: u32 = 44;
pub(crate) const MENU_QUIT: u32 = 45;
/// 迷你模式开关
pub(crate) const MENU_MINI: u32 = 46;

/// `GET_APPCOMMAND_LPARAM` 的等价实现（winapi 里是宏，这里手算）
const APPCOMMAND_MASK: u32 = 0x0FFF;

thread_local! {
    /// nwg 的 Notice 发送端：窗口过程只能通过它唤醒事件循环
    static NOTICE: RefCell<Option<nwg::NoticeSender>> = const { RefCell::new(None) };
}

static PENDING: AtomicU8 = AtomicU8::new(0);
static QUIT_OK: AtomicBool = AtomicBool::new(false);
/// 窗口是否正藏在托盘里（OnPaint 据此跳过绘制，避免重建后备缓冲）
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// 托盘是否真的加进去了。加不上就不能"隐藏"，否则窗口消失后再也找不回来
static TRAY_OK: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_hidden() -> bool { HIDDEN.load(Ordering::SeqCst) }

pub(crate) fn ready() -> bool { TRAY_OK.load(Ordering::SeqCst) }

pub(crate) fn set_notice(s: nwg::NoticeSender) {
    NOTICE.with(|n| *n.borrow_mut() = Some(s));
}

fn notify() {
    NOTICE.with(|n| {
        if let Some(s) = n.borrow().as_ref() { s.notice(); }
    });
}

pub(crate) fn take_action() -> Option<u8> {
    match PENDING.swap(0, Ordering::SeqCst) {
        0 => None,
        a => Some(a),
    }
}

/// 允许真正退出（托盘菜单「退出」）
pub(crate) fn allow_quit() { QUIT_OK.store(true, Ordering::SeqCst); }

unsafe fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn set_w(buf: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(buf.len().saturating_sub(1)).collect();
    for (i, c) in w.iter().enumerate() { buf[i] = *c; }
    buf[w.len()] = 0;
}

/// 托盘诊断日志：`NIM_ADD` 失败时系统不给任何反馈，只能靠这里落盘。
/// 写到 `%APPDATA%/RustPlayer/tray.log`，格式简单、可追加、不参与业务。
fn log(msg: &str) {
    // 终端 + 文件双写：文件万一写不出来（权限/杀软），cargo run 的窗口里也能看到
    eprintln!("[tray] {}", msg);
    let dir = crate::config::Config::dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true).append(true).open(dir.join("tray.log")) {
        let _ = writeln!(f, "{}", msg);
    }
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uCallbackMessage = WM_TRAY;
    n
}

unsafe fn window_icon(hwnd: HWND) -> HICON {
    // 托盘是 16px 图标，优先取 SMALL；取不到再退回 BIG（系统会缩放）
    let small = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
    if !small.is_null() { return small; }
    let h = SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) as HICON;
    if !h.is_null() { return h; }
    let inst = GetModuleHandleW(ptr::null());
    LoadImageW(inst, 1 as *const u16, IMAGE_ICON,
               GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON),
               LR_DEFAULTCOLOR) as HICON
}


/// 已经拿到的图标句柄：explorer 重启后重注册要复用它
static ICON: AtomicUsize = AtomicUsize::new(0);
/// `RegisterWindowMessageW("TaskbarCreated")` 的返回值
static TASKBAR_CREATED: AtomicUsize = AtomicUsize::new(0);

unsafe fn add_once(hwnd: HWND, cb: u32, flags: u32, icon: HICON, tip: &str) -> (bool, u32) {
    let mut n = base(hwnd);
    n.cbSize = cb;
    n.uFlags = flags;
    n.hIcon = icon;
    if !tip.is_empty() { set_w(&mut n.szTip, tip); }
    // Shell_NotifyIcon 自己不设 GetLastError，不先清零就会读到上一次调用的残留
    SetLastError(0);
    let ok = Shell_NotifyIconW(NIM_ADD, &mut n) != 0;
    (ok, GetLastError())
}

/// 用一个「干净的普通窗口」复测 `NIM_ADD`，用来区分两种失败：
/// 我们的主窗口有问题（子类化 / 样式），还是整个环境拒绝（UIPI / 第三方任务栏）。
unsafe fn probe_plain_window(icon: HICON) -> bool {
    let hinst = GetModuleHandleW(ptr::null());
    let cls = wide("RustPlayerTrayProbe");
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(DefWindowProcW);
    wc.hInstance = hinst;
    wc.lpszClassName = cls.as_ptr();
    RegisterClassW(&wc); // 已注册时返回 0，无妨
    let h = CreateWindowExW(0, cls.as_ptr(), wide("probe").as_ptr(),
                            WS_OVERLAPPED, 0, 0, 0, 0,
                            ptr::null_mut(), ptr::null_mut(), hinst, ptr::null_mut());
    if h.is_null() {
        log("probe: 创建探针窗口失败");
        return false;
    }
    let (ok, err) = add_once(h, 976, NIF_MESSAGE | NIF_ICON | NIF_TIP, icon, "probe");
    log(&format!("probe: 普通窗口 NIM_ADD ok={} err={} hwnd=0x{:X}", ok, err, h as usize));
    if ok {
        let mut n = base(h);
        n.cbSize = 976;
        Shell_NotifyIconW(NIM_DELETE, &mut n);
    }
    DestroyWindow(h);
    ok
}

/// 注册通知区域图标；`init` 与 `TaskbarCreated` 复用同一份逻辑。
unsafe fn register(hwnd: HWND) -> bool {
    let mut icon = ICON.load(Ordering::SeqCst) as HICON;
    if icon.is_null() {
        icon = window_icon(hwnd);
        if icon.is_null() {
            // 兜底成系统默认图标：哪怕丑，也比"取消里什么都没有"强
            icon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
        }
        if icon.is_null() {
            log("register: 图标句柄为空（WM_GETICON 与 IDI_APPLICATION 都失败）");
            return false;
        }
        ICON.store(icon as usize, Ordering::SeqCst);
    }
    // 逐项排除：尺寸 → 少一个字段 → 再少一个。哪一档突然成功就说明问题在哪个字段上。
    let full = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    let plans: [(u32, u32, HICON, &str); 5] = [
        (976, full, icon, "RustPlayer"),
        (952, full, icon, "RustPlayer"),
        (976, NIF_MESSAGE | NIF_ICON, icon, ""),
        (976, NIF_MESSAGE | NIF_TIP, ptr::null_mut(), "RustPlayer"),
        (976, NIF_MESSAGE, ptr::null_mut(), ""),
    ];
    for (cb, flags, ic, tip) in plans {
        let (ok, err) = add_once(hwnd, cb, flags, ic, tip);
        log(&format!("register: cbSize={} flags={:#x} ok={} err={} hwnd=0x{:X} icon=0x{:X}",
                     cb, flags, ok, err, hwnd as usize, ic as usize));
        if ok {
            TRAY_OK.store(true, Ordering::SeqCst);
            // 靠"没有图标/提示"的降级组合成功时，用 MODIFY 把图标和提示补回去
            if flags & NIF_ICON == 0 || flags & NIF_TIP == 0 {
                let mut n = base(hwnd);
                n.cbSize = cb;
                n.uFlags = NIF_ICON | NIF_TIP;
                n.hIcon = icon;
                set_w(&mut n.szTip, "RustPlayer");
                Shell_NotifyIconW(NIM_MODIFY, &mut n);
                log("register: 已用 NIM_MODIFY 补回图标与提示");
            }
            return true;
        }
    }
    // 全部组合都失败：换一个完全干净的窗口再试一次，二分定位问题在窗口还是在环境
    log("register: 全部组合失败，改用探针窗口复测");
    let probe = probe_plain_window(icon);
    log(&format!("register: probe_ok={}", probe));
    false
}

/// 建托盘图标。不注册全局热键：媒体键交给 WM_APPCOMMAND。
/// 返回是否真的加进去了——加不上时调用方**不能**把窗口藏起来。
/// 只读诊断：用 `PROCESS_QUERY_INFORMATION` 打开 shell 进程。
///
/// - 打开成功 = shell 与本进程同级或更低，**UIPI 不是拦路虎**（托盘失败另有原因）；
/// - 打开失败且 `err=5` = shell 的完整性级别更高（通常是 explorer 被提权），
///   普通进程发给它的窗口消息会被 UIPI 丢掉，`NIM_ADD` 必然 `ERROR_ACCESS_DENIED`。
///
/// 不提权、不改任何状态，只写一行日志。
unsafe fn log_uipi_hint(shell: HWND) {
    let mut pid: DWORD = 0;
    GetWindowThreadProcessId(shell, &mut pid);
    if pid == 0 { return; }
    let h = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
    let err = GetLastError();
    if h.is_null() {
        log(&format!("uipi: shell_pid={} query_ok=false err={}（err=5 即 shell 权限更高）", pid, err));
    } else {
        log(&format!("uipi: shell_pid={} query_ok=true（同级或更低，托盘失败另有原因）", pid));
        CloseHandle(h);
    }
}

pub(crate) unsafe fn init(hwnd: HWND) -> bool {
    let id = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
    TASKBAR_CREATED.store(id as usize, Ordering::SeqCst);
    // 顺手探一下 explorer 的托盘窗口是否存在：为 0 说明任务栏不是标准 explorer
    let tray_wnd = FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null());
    let shell = GetShellWindow();
    log(&format!("init: TaskbarCreated={} Shell_TrayWnd=0x{:X} ShellWindow=0x{:X} hwnd=0x{:X}",
                 id, tray_wnd as usize, shell as usize, hwnd as usize));
    log_uipi_hint(shell);
    register(hwnd)
}

pub(crate) unsafe fn remove(hwnd: HWND) {
    let mut n = base(hwnd);
    Shell_NotifyIconW(NIM_DELETE, &mut n);
}

/// 托盘悬浮提示：当前曲目
pub(crate) unsafe fn set_tip(hwnd: HWND, text: &str) {
    let mut n = base(hwnd);
    n.uFlags = NIF_TIP;
    set_w(&mut n.szTip, text);
    Shell_NotifyIconW(NIM_MODIFY, &mut n);
}

/// 隐藏到托盘，并弹一次气泡告诉用户"程序在哪"。
/// 托盘不可用时**只返回 false**，由调用方决定怎么降级（现在是缩成迷你窗）——
/// 这里不擅自最小化，避免"最小化动画 + 再改窗口尺寸"的双重跳动。
pub(crate) unsafe fn hide_to_tray(hwnd: HWND, tip: &str) -> bool {
    if !ready() {
        // 首次可能 explorer 还没就绪：补注册一次再决定
        log("hide_to_tray: 未就绪，重试注册");
        register(hwnd);
    }
    if !ready() {
        log("hide_to_tray: 注册仍失败，交给主循环降级");
        return false;
    }
    ShowWindow(hwnd, SW_HIDE);
    HIDDEN.store(true, Ordering::SeqCst);
    let mut n = base(hwnd);
    n.uFlags = NIF_INFO;
    set_w(&mut n.szInfoTitle, "已隐藏到托盘");
    set_w(&mut n.szInfo, &format!("{}  ·  单击托盘图标恢复", tip));
    n.dwInfoFlags = NIIF_INFO;
    Shell_NotifyIconW(NIM_MODIFY, &mut n);
    true
}

/// 弹托盘菜单，返回选中的命令（0 = 没选）
pub(crate) unsafe fn show_menu(hwnd: HWND, playing: bool) -> u32 {
    let menu = CreatePopupMenu();
    if menu.is_null() { return 0; }
    let show = wide("显示主界面");
    let toggle = wide(if playing { "暂停" } else { "播放" });
    let prev = wide("上一首");
    let next = wide("下一首");
    let quit = wide("退出");
    let mini = wide("迷你模式");
    AppendMenuW(menu, MF_STRING, MENU_SHOW as usize, show.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_PLAY_PAUSE as usize, toggle.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_PREV as usize, prev.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_NEXT as usize, next.as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_MINI as usize, mini.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, quit.as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // 菜单必须先有前台窗口，否则点外面不会消失
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY,
                             pt.x, pt.y, 0, hwnd, ptr::null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    cmd as u32
}

/// 窗口过程里的托盘 / 媒体键 / 关闭消息。
/// 返回 `Some(v)` 表示已消费且窗口过程应直接返回 `v`；`None` 表示继续往下传。
pub(crate) unsafe fn handle_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> Option<isize> {
    // explorer 重启 / 注销登录后，所有通知区域图标都会消失：收到通知就重新注册
    let tc = TASKBAR_CREATED.load(Ordering::SeqCst) as UINT;
    if tc != 0 && msg == tc {
        log("TaskbarCreated: explorer 重启，重新注册托盘图标");
        TRAY_OK.store(false, Ordering::SeqCst);
        register(hwnd);
        return Some(0);
    }
    if msg == WM_APPCOMMAND {
        // 高 12 位是命令码（低 4 位是输入设备/来源标志）
        let cmd = ((l as u32 >> 16) & APPCOMMAND_MASK) as i16;
        let act = match cmd {
            x if x == APPCOMMAND_MEDIA_PLAY_PAUSE => ACT_PLAY_PAUSE,
            x if x == APPCOMMAND_MEDIA_PREVIOUSTRACK => ACT_PREV,
            x if x == APPCOMMAND_MEDIA_NEXTTRACK => ACT_NEXT,
            // 其它 APPCOMMAND（停止/音量/浏览器…）原样放行，交给系统默认处理
            _ => return None,
        };
        PENDING.store(act, Ordering::SeqCst);
        notify();
        // 返回 TRUE：告诉系统这个 APPCOMMAND 已被处理，别再走默认行为
        return Some(1);
    }
    if msg == WM_HIDE_TRAY {
        // 隐藏这个动作在窗口过程里直接做完：不依赖 Notice，才不会"点了没反应"。
        // 成功 → 进托盘；失败 → 主循环降级成迷你窗（窗口还在，能控制播放）。
        let ok = hide_to_tray(hwnd, "RustPlayer");
        PENDING.store(if ok { ACT_HIDE } else { ACT_HIDE_FAILED }, Ordering::SeqCst);
        notify();
        return Some(0);
    }
    if msg == WM_TRAY {
        let ev = (l as u32) & 0xFFFF;
        if ev == WM_LBUTTONUP {
            PENDING.store(ACT_SHOW, Ordering::SeqCst);
            notify();
        } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
            PENDING.store(ACT_MENU, Ordering::SeqCst);
            notify();
        }
        return Some(0);
    }
    // 关闭 = 隐藏到托盘；托盘菜单「退出」把 QUIT_OK 置真后才真正销毁。
    // 托盘没建成时放行 WM_CLOSE：正常退出，而不是"窗口消失、无处找回"。
    if msg == WM_CLOSE && !QUIT_OK.load(Ordering::SeqCst) && ready() {
        PENDING.store(ACT_HIDE, Ordering::SeqCst);
        notify();
        return Some(0);
    }
    let _ = w;
    let _ = hwnd;
    None
}

/// 主循环恢复窗口
pub(crate) unsafe fn restore(hwnd: HWND) {
    HIDDEN.store(false, Ordering::SeqCst);
    ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
}
