//! 后台曲库扫描（零 UI / 零 Win32，只依赖 std + `flac` / `scan_cache`）。
//!
//! 三条约定：
//! 1. 后台线程**只读磁盘**、只产出 `Outcome`；绝不碰 `State` / HWND / GDI。
//! 2. 进度写 `Arc<Progress>` 的原子量，UI 线程直接读，不靠消息往返。
//! 3. 结果一次性交回：应用阶段是纯内存操作（毫秒级），耗时全在线程里。
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;

use crate::flac::{is_supported, scan_track, Track};

/// 是否有扫描任务在跑。Ticker 线程用它决定要不要定期重绘进度条；
/// 由 `spawn` 置 true，由 `State::poll_scan` 取走结果时清 false。
pub(crate) static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) struct Progress {
    pub(crate) total: AtomicUsize,
    pub(crate) done: AtomicUsize,
    pub(crate) cancel: AtomicBool,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            total: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
            cancel: AtomicBool::new(false),
        }
    }
}

impl Progress {
    pub(crate) fn ratio(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f32 / t as f32).clamp(0.0, 1.0)
    }

    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// 扫描结果。`removed` 存**路径**而不是下标：下标重映射是 UI 线程的事。
pub(crate) struct Outcome {
    pub(crate) added: Vec<Track>,
    pub(crate) updated: Vec<Track>,
    pub(crate) removed: HashSet<String>,
    pub(crate) errors: usize,
    pub(crate) cancelled: bool,
}

/// 起一个一次性扫描线程。调用方把 `Receiver` 存进 `State`，每帧 `try_recv`。
pub(crate) fn spawn(paths: Vec<String>, known: Vec<String>) -> (Arc<Progress>, Receiver<Outcome>) {
    let progress = Arc::new(Progress::default());
    let (tx, rx) = channel();
    let p = progress.clone();
    ACTIVE.store(true, Ordering::Relaxed);
    thread::spawn(move || {
        let out = run(&paths, &known, &p);
        let _ = tx.send(out);
        // 不在这里清 ACTIVE：结果还没被应用时先撤进度条会闪一下
    });
    (progress, rx)
}

/// 深度优先收集音频文件。`DirEntry::file_type` 不跟随 reparse point，
/// 所以指回上层的 junction 不会造成死循环；深度上限是第二道保险。
pub(crate) fn collect_audio(dir: &Path, out: &mut Vec<String>, depth: u32, progress: &Progress) {
    if depth > 16 || progress.cancelled() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if progress.cancelled() {
            return;
        }
        let p = e.path();
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            collect_audio(&p, out, depth + 1, progress);
            continue;
        }
        let p_str = p.to_string_lossy();
        if is_supported(&p_str) {
            out.push(p_str.to_string());
        }
    }
}

/// `path` 是否落在本次扫描覆盖的目录（或单文件）下。
/// 只用来判断"没扫到 = 被删了"，所以宁可保守：不在任何根下的曲目一律不动。
fn under_roots(path: &str, roots: &[String]) -> bool {
    let p = Path::new(path);
    roots.iter().any(|r| !r.is_empty() && p.starts_with(Path::new(r)))
}

/// 删除计划：已知曲目里没出现在 `found`、且确实属于本次扫描范围的路径。
/// 抽成纯函数是为了能单测 —— 误删用户曲目是这里最贵的 bug。
pub(crate) fn planned_removals(known: &[String], found: &HashSet<String>, roots: &[String]) -> HashSet<String> {
    known
        .iter()
        .filter(|p| !found.contains(*p) && under_roots(p, roots))
        .cloned()
        .collect()
}

/// 同步执行一次扫描（命令行启动用；正常启动走 `spawn`）。
pub(crate) fn run(paths: &[String], known: &[String], progress: &Progress) -> Outcome {
    let mut out = Outcome {
        added: Vec::new(),
        updated: Vec::new(),
        removed: HashSet::new(),
        errors: 0,
        cancelled: false,
    };

    // 1) 先枚举文件：总量准了进度条才准，枚举本身不解析元数据
    let mut files: Vec<String> = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            collect_audio(path, &mut files, 0, progress);
        } else if is_supported(p) {
            files.push(p.clone());
        }
        if progress.cancelled() {
            // 枚举没走完就取消：`found` 不完整，绝对不能据此删歌
            out.cancelled = true;
            return out;
        }
    }
    files.sort();
    files.dedup();
    progress.total.store(files.len(), Ordering::Relaxed);

    let found: HashSet<String> = files.iter().cloned().collect();
    let known_set: HashSet<&str> = known.iter().map(|s| s.as_str()).collect();
    let mut cache = crate::scan_cache::load();
    let mut dirty = false;

    // 2) 逐个对比指纹：没变的不打开文件
    for (i, f) in files.iter().enumerate() {
        if progress.cancelled() {
            out.cancelled = true;
            break;
        }
        progress.done.store(i + 1, Ordering::Relaxed);

        let fp = crate::scan_cache::fingerprint(f);
        let hit = fp.and_then(|(sz, mt)| {
            cache.get(f)
                .filter(|e| e.size == sz && e.mtime == mt)
                .map(|e| e.to_track(f))
        });

        if known_set.contains(f.as_str()) {
            // 已入库：指纹一致就跳过；变了才重解析。解析失败保留旧条目，
            // 不让"一次读失败"把用户的歌从曲库里弄丢。
            if hit.is_some() || fp.is_none() {
                continue;
            }
            match scan_track(f) {
                Some(tr) => {
                    if let Some((sz, mt)) = fp {
                        cache.insert(f.clone(), crate::scan_cache::Entry::from_track(&tr, sz, mt));
                        dirty = true;
                    }
                    out.updated.push(tr);
                }
                None => out.errors += 1,
            }
            continue;
        }

        let tr = match hit {
            Some(t) => Some(t),
            None => {
                let parsed = scan_track(f);
                if parsed.is_none() {
                    out.errors += 1;
                }
                if let (Some(tr), Some((sz, mt))) = (parsed.as_ref(), fp) {
                    cache.insert(f.clone(), crate::scan_cache::Entry::from_track(tr, sz, mt));
                    dirty = true;
                }
                parsed
            }
        };
        if let Some(tr) = tr {
            out.added.push(tr);
        }
    }

    // 3) 删除：取消时不删（枚举虽然完整，但用户可能只想停下看看）
    if !out.cancelled {
        out.removed = planned_removals(known, &found, paths);
    }
    if dirty || !out.removed.is_empty() {
        crate::scan_cache::save(&cache, &found);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|s| s.to_string()).collect()
    }

    /// 磁盘上没有了的歌必须进删除计划（旧实现永远返回空）。
    #[test]
    fn planned_removals_finds_missing_files() {
        let files = known(&["C:/Music/a.flac", "C:/Music/b.flac"]);
        let mut found = HashSet::new();
        found.insert("C:/Music/a.flac".to_string());
        let gone = planned_removals(&files, &found, &known(&["C:/Music"]));
        assert_eq!(gone.len(), 1);
        assert!(gone.contains("C:/Music/b.flac"));
    }

    /// 不在本次扫描范围内的曲目（命令行 / 拖入的单文件）不许被"没扫到"误删。
    #[test]
    fn planned_removals_keeps_tracks_outside_roots() {
        let files = known(&["D:/Downloads/one.mp3"]);
        let gone = planned_removals(&files, &HashSet::new(), &known(&["C:/Music"]));
        assert!(gone.is_empty());
    }

    /// 前缀相近的目录不能被当成子目录（C:\Music 不能吃掉 C:\Music2）。
    #[test]
    fn under_roots_is_component_wise() {
        let roots = known(&["C:/Music"]);
        assert!(under_roots("C:/Music/sub/a.flac", &roots));
        assert!(!under_roots("C:/Music2/a.flac", &roots));
    }

    /// 进度比值要能除零自保（还没枚举出文件时 total 为 0）。
    #[test]
    fn progress_ratio_is_safe_before_total_is_known() {
        let p = Progress::default();
        assert_eq!(p.ratio(), 0.0);
        p.total.store(4, Ordering::Relaxed);
        p.done.store(3, Ordering::Relaxed);
        assert!((p.ratio() - 0.75).abs() < 1e-6);
        assert_eq!(p.counts(), (3, 4));
    }
}
