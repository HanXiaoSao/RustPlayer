//! 轻量按天日志（纯 std，无第三方依赖）。
//!
//! 写入 `%APPDATA%/RustPlayer/logs/rustplayer-YYYY-MM-DD.log`，保留最近 7 天。
//! 只记录关键事件（启动/扫描/播放错误/配置保存失败/热键），不进入音频实时回调。
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static LOCK: Mutex<()> = Mutex::new(());

fn log_dir() -> std::path::PathBuf {
    crate::config::Config::dir().join("logs")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

fn stamp() -> (String, String) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, mo, d) = civil_from_days(days);
    let date = format!("{y:04}-{mo:02}-{d:02}");
    let time = format!("{:02}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60);
    (date, time)
}

fn write(level: &str, msg: &str) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = log_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let (date, time) = stamp();
    prune(&dir, &date);
    let path = dir.join(format!("rustplayer-{date}.log"));
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} [{level}] {}", time, msg);
    }
}

fn prune(dir: &std::path::Path, today: &str) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut days: Vec<String> = rd.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let rest = name.strip_prefix("rustplayer-")?.strip_suffix(".log")?;
        (rest.len() == 10).then(|| rest.to_string())
    }).collect();
    days.sort();
    days.dedup();
    let excess = days.len().saturating_sub(7);
    for d in days.into_iter().take(excess) {
        if d != today {
            let _ = fs::remove_file(dir.join(format!("rustplayer-{d}.log")));
        }
    }
}

pub(crate) fn info(msg: &str) { write("INFO", msg); }
pub(crate) fn warn(msg: &str) { write("WARN", msg); }
pub(crate) fn error(msg: &str) { write("ERROR", msg); }

#[cfg(test)]
mod tests {
    use super::civil_from_days;

    #[test]
    fn civil_date_conversion() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(365), (1971, 1, 1));
    }
}
