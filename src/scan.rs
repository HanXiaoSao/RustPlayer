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

/// 结构性问题计数：只统计"目录树没枚举完整"。
/// 与 `Outcome::errors`（元数据解析失败）性质不同——后者不该阻止删除同步。
/// 根路径不存在 / 不可访问 / 不是目录，也计入 `read_dir`（根枚举失败）。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct ScanIssues {
    pub(crate) read_dir: usize,
    pub(crate) iter: usize,
    pub(crate) file_type: usize,
    pub(crate) depth: usize,
}

impl ScanIssues {
    fn merge(&mut self, other: ScanIssues) {
        self.read_dir += other.read_dir;
        self.iter += other.iter;
        self.file_type += other.file_type;
        self.depth += other.depth;
    }

    fn total(self) -> usize {
        self.read_dir + self.iter + self.file_type + self.depth
    }

    /// 给 `State.notice` 用的一行摘要，不新造 UI。
    pub(crate) fn summary(self) -> String {
        format!("{} 个目录不可读 / {} 项枚举失败 / {} 次类型查询失败 / {} 处深度截断",
                self.read_dir, self.iter, self.file_type, self.depth)
    }
}

/// 枚举的完整性报告：`files` 是本次子树新收集到的文件数。
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct ScanReport {
    pub(crate) files: usize,
    pub(crate) issues: ScanIssues,
}

/// 扫描结果。`removed` 存**路径**而不是下标：下标重映射是 UI 线程的事。
/// `complete` 为 false 时，`found` 只是"能看到的一部分"，绝不能据此生成删除计划。
pub(crate) struct Outcome {
    pub(crate) added: Vec<Track>,
    pub(crate) updated: Vec<Track>,
    pub(crate) removed: HashSet<String>,
    pub(crate) errors: usize,
    pub(crate) cancelled: bool,
    pub(crate) complete: bool,
    pub(crate) issues: ScanIssues,
}

/// 起一个一次性扫描线程。调用方把 `Receiver` 存进 `State`，每帧 `try_recv`。
#[cfg(test)]
pub(crate) fn spawn(paths: Vec<String>, known: Vec<String>) -> (Arc<Progress>, Receiver<Outcome>) {
    spawn_opts(paths, known, true)
}

/// 起一个一次性扫描线程，`recursive = false` 时只扫每个根目录的第一层文件。
pub(crate) fn spawn_opts(paths: Vec<String>, known: Vec<String>, recursive: bool)
    -> (Arc<Progress>, Receiver<Outcome>) {
    let progress = Arc::new(Progress::default());
    let (tx, rx) = channel();
    let p = progress.clone();
    ACTIVE.store(true, Ordering::Relaxed);
    thread::spawn(move || {
        let out = run_opts(&paths, &known, &p, recursive);
        let _ = tx.send(out);
        // 不在这里清 ACTIVE：结果还没被应用时先撤进度条会闪一下
    });
    (progress, rx)
}

/// 深度优先收集音频文件。`DirEntry::file_type` 不跟随 reparse point，
/// 所以指回上层的 junction 不会造成死循环；深度上限是第二道保险。
#[cfg(test)]
pub(crate) fn collect_audio(dir: &Path, out: &mut Vec<String>, depth: u32,
                            progress: &Progress) -> ScanReport {
    collect_audio_opts(dir, out, depth, progress, true)
}

/// `recursive = false` 时只收集当前目录下的音频文件，子目录直接跳过（不算错误）。
pub(crate) fn collect_audio_opts(dir: &Path, out: &mut Vec<String>, depth: u32,
                                 progress: &Progress, recursive: bool) -> ScanReport {
    let before = out.len();
    let mut issues = ScanIssues::default();
    if depth > 16 {
        issues.depth += 1;
        return ScanReport { files: 0, issues };
    }
    if progress.cancelled() {
        return ScanReport { files: 0, issues };
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => {
            issues.read_dir += 1;
            return ScanReport { files: 0, issues };
        }
    };
    for e in rd {
        if progress.cancelled() {
            return ScanReport { files: out.len() - before, issues };
        }
        // 目录项迭代错误必须计数：flatten() 会把它当成"这一项不存在"，
        // 于是 found 少一截，后面的删除计划就可能删掉真实存在的歌。
        let e = match e {
            Ok(e) => e,
            Err(_) => { issues.iter += 1; continue; }
        };
        // file_type 不跟随 reparse point：指向别处的 junction / symlink 不会被当目录递归，
        // 这是刻意策略（避免环与跨盘扫飞），不算错误。这里只把"查询失败"当错误。
        let ft = match e.file_type() {
            Ok(ft) => ft,
            Err(_) => { issues.file_type += 1; continue; }
        };
        if ft.is_dir() {
            if recursive {
                let sub = collect_audio_opts(&e.path(), out, depth + 1, progress, true);
                issues.merge(sub.issues);
            }
            continue;
        }
        let p_str = e.path().to_string_lossy().to_string();
        if is_supported(&p_str) {
            out.push(p_str);
        }
    }
    ScanReport { files: out.len() - before, issues }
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
#[cfg(test)]
pub(crate) fn run(paths: &[String], known: &[String], progress: &Progress) -> Outcome {
    run_opts(paths, known, progress, true)
}

pub(crate) fn run_opts(paths: &[String], known: &[String], progress: &Progress,
                       recursive: bool) -> Outcome {
    let mut out = Outcome {
        added: Vec::new(),
        updated: Vec::new(),
        removed: HashSet::new(),
        errors: 0,
        cancelled: false,
        complete: false,
        issues: ScanIssues::default(),
    };

    // 1) 先枚举文件：总量准了进度条才准，枚举本身不解析元数据
    let mut files: Vec<String> = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            let report = collect_audio_opts(path, &mut files, 0, progress, recursive);
            out.issues.merge(report.issues);
        } else if path.is_file() && is_supported(p) {
            // 单文件根目录是合法输入
            files.push(p.clone());
        } else {
            // 盘未挂载 / 路径不存在 / 指向的不是音频文件：这不是"里面没有歌"，
            // 而是"这次没看全"，必须阻止删除同步。
            out.issues.read_dir += 1;
        }
        if progress.cancelled() {
            // 枚举没走完就取消：`found` 不完整，绝对不能据此删歌
            out.cancelled = true;
            return out;
        }
    }
    out.complete = out.issues.total() == 0;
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
            out.complete = false;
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

    // 3) 删除：取消或枚举不完整都不删。found 残缺时"没找到"不等于"被删了"——
    //    移动硬盘未挂载就会让整棵子树消失，生成删除计划 = 直接清空曲库。
    if !out.cancelled && out.complete {
        out.removed = planned_removals(known, &found, paths);
    }
    // 同理：不完整的 found 也不能写回 scan.bin，否则下次启动会把"看不见"当成"已删除"。
    // 已解析成功的新曲仍留在 out.added 里，UI 照常入库。
    if !cfg!(test) && out.complete && (dirty || !out.removed.is_empty()) {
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

    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;
    static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

    /// 每个测试独立目录，不碰用户的曲库与 test_flac100。
    fn tmp_root(tag: &str) -> PathBuf {
        let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "rustplayer_scan_{}_{}_{}", tag, std::process::id(), n));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn complete_scan_still_removes_missing_files() {
        let root = tmp_root("complete");
        let gone = root.join("gone.flac").to_string_lossy().to_string();
        let out = run(&[root.to_string_lossy().to_string()], std::slice::from_ref(&gone), &Progress::default());
        assert!(out.complete);
        assert!(!out.cancelled);
        assert_eq!(out.issues.total(), 0);
        assert_eq!(out.removed.len(), 1);
        assert!(out.removed.contains(&gone));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_root_is_incomplete_and_never_removes() {
        let root = tmp_root("missing");
        let root_s = root.to_string_lossy().to_string();
        let known = root.join("a.flac").to_string_lossy().to_string();
        let _ = fs::remove_dir_all(&root); // 模拟移动硬盘未挂载
        let out = run(&[root_s], &[known], &Progress::default());
        assert!(!out.complete);
        assert_eq!(out.issues.read_dir, 1);
        assert!(out.removed.is_empty());
    }

    #[test]
    fn read_dir_failure_is_counted_not_swallowed() {
        let root = tmp_root("rd");
        let file = root.join("not_a_dir.flac");
        fs::write(&file, b"x").unwrap();
        let mut found = Vec::new();
        let report = collect_audio(&file, &mut found, 0, &Progress::default());
        assert_eq!(report.files, 0);
        assert_eq!(report.issues.read_dir, 1);
        assert!(found.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn depth_truncation_is_incomplete_and_never_removes() {
        let root = tmp_root("depth");
        let mut nested = root.clone();
        for _ in 0..18 {
            nested = nested.join("d");
            fs::create_dir_all(&nested).unwrap();
        }
        let known = nested.join("old.flac").to_string_lossy().to_string();
        let out = run(&[root.to_string_lossy().to_string()], &[known], &Progress::default());
        assert!(!out.complete);
        assert!(out.issues.depth > 0);
        assert!(out.removed.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn metadata_failure_does_not_break_completeness_or_remove() {
        let root = tmp_root("meta");
        let f = root.join("bad.flac");
        fs::write(&f, b"not a flac").unwrap();
        let known = f.to_string_lossy().to_string();
        let out = run(&[root.to_string_lossy().to_string()], std::slice::from_ref(&known), &Progress::default());
        assert!(out.complete);
        assert_eq!(out.issues.total(), 0);
        assert!(out.removed.is_empty()); // 枚举完整，这一首"看得见"就不能删
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cancelled_scan_never_removes() {
        let root = tmp_root("cancel");
        let known = root.join("a.flac").to_string_lossy().to_string();
        let p = Progress::default();
        p.cancel();
        let out = run(&[root.to_string_lossy().to_string()], &[known], &p);
        assert!(out.cancelled);
        assert!(!out.complete);
        assert!(out.removed.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
