//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

impl State {
    pub(crate) fn scan_running(&self) -> bool {
        self.scan.is_some()
    }

    /// (已处理, 总数)。总数在枚举结束前是 0，绘制要能容忍。
    pub(crate) fn scan_counts(&self) -> (usize, usize) {
        self.scan.as_ref().map(|j| j.progress.counts()).unwrap_or((0, 0))
    }

    pub(crate) fn scan_ratio(&self) -> f32 {
        self.scan.as_ref().map(|j| j.progress.ratio()).unwrap_or(0.0)
    }

    /// 请求取消：后台在下一个文件处停下，把已完成的部分交回来。
    pub(crate) fn cancel_scan(&mut self) {
        if let Some(j) = &self.scan {
            j.progress.cancel();
        }
    }

    /// 扫描进行中收到的重扫请求：合并路径，本轮结束后由 `apply_scan` 补跑。
    pub(crate) fn queue_scan(&mut self, paths: &[String]) {
        let slot = self.pending_scan.get_or_insert_with(Vec::new);
        for p in paths {
            if !slot.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                slot.push(p.clone());
            }
        }
    }

    /// 非阻塞收结果。拿到 `Some` 时任务已结束，`scan` 同时清空。
    pub(crate) fn poll_scan(&mut self) -> Option<Outcome> {
        let job = self.scan.as_ref()?;
        match job.rx.try_recv() {
            Ok(out) => {
                self.scan = None;
                crate::scan::ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
                if !out.complete && !out.cancelled {
                    self.notice = Some(format!("扫描不完整，已跳过删除同步：{}", out.issues.summary()));
                }
                Some(out)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.scan = None;
                crate::scan::ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
                None
            }
        }
    }
}
