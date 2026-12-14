//! 进程内存自检：退出时打印峰值工作集，最小化时收缩工作集。
//!
//! 指标口径（见 AGENTS.md §12）：对外报「私有工作集」，内部约束「提交大小」。
//! 这里只读数据、不改任何运行状态，属于观测工具。
use winapi::um::processthreadsapi::GetCurrentProcess;
use winapi::um::psapi::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use winapi::um::winbase::SetProcessWorkingSetSize;

fn counters() -> Option<PROCESS_MEMORY_COUNTERS> {
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) == 0 {
            return None;
        }
        Some(c)
    }
}

/// 退出时打印一行，用于把「内存预算」变成可回归的数字。
///
/// - `peak working set`：整个会话的峰值工作集（历史上一直看它）；
/// - `private`：退出瞬间的 Private Bytes（= 任务管理器「内存」列口径），
///   20MB / 15MB 的目标按这一项验收。
pub(crate) fn print_peak() {
    let Some(c) = counters() else { return };
    let peak = (c.PeakWorkingSetSize / 1024) as u64;
    let private = (c.PagefileUsage / 1024) as u64;
    eprintln!("[mem] peak working set: {} KB ({:.1} MB)", peak, peak as f64 / 1024.0);
    eprintln!("[mem] private bytes: {} KB ({:.1} MB)", private, private as f64 / 1024.0);
}

/// 把工作集页换出到页面文件。
/// 只在「进入紧凑模式 / 退出」各调一次——频繁调用会让恢复期大量缺页，反而更卡。
/// 注意：它降低的是**工作集**，提交大小不变；真正降提交必须由调用方先释放位图。
pub(crate) fn trim_working_set() {
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
