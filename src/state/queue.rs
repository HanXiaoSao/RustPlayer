//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

impl State {
    pub(crate) fn queue_source(&self) -> Vec<usize> {
        self.visible_tracks()
    }

    /// 播放队列唯一数据源：只有用户显式加入的歌。
    /// 返回切片，避免每次绘制 / 命中都 clone 一遍队列。
    pub(crate) fn queue_display(&self) -> &[usize] {
        &self.queue
    }

    pub(crate) fn queue_view(&self) -> Vec<usize> {
        if !self.queue.is_empty() {
            return self.queue.clone();
        }
        self.queue_source()
    }

    /// 把队列第 `from` 行搬到落点 `to`（0..=len，等于 from+1 视为原地）。
    /// `shuffle` 是队列的同一批下标，必须跟着移动，否则切歌顺序会和弹窗显示对不上。
    pub(crate) fn move_queue(&mut self, from: usize, to: usize) {
        let n = self.queue.len();
        if from >= n { return; }
        let to = to.min(n);
        if to == from || to == from + 1 { return; }
        let ins = if to > from { to - 1 } else { to };
        let item = self.queue.remove(from);
        self.queue.insert(ins, item);
        if self.shuffle.len() == n {
            let it = self.shuffle.remove(from);
            self.shuffle.insert(ins, it);
        }
        // 行号全变了，旧的"单击选中"没有意义
        self.queue_selected = None;
    }

    // ---- 多选 ---------------------------------------------------------

    /// 当前页可见的曲目顺序（搜索结果页用搜索结果，其余用行表）。
    pub(crate) fn insert_next(&mut self, ti: usize) {
        if self.queue.is_empty() {
            self.queue = vec![ti];
            self.shuffle.clear();
            self.shuffle_pos = 0;
            return;
        }
        if self.queue.len() < 2 && self.queue[0] == ti {
            return;
        }
        let at = self.current
            .and_then(|c| self.queue.iter().position(|&x| x == c))
            .map(|p| p + 1)
            .unwrap_or(0);
        // 已经紧挨着当前曲目就不用再插一次
        if self.queue.get(at) == Some(&ti) { return; }
        self.queue.retain(|&x| x != ti);
        let at = at.min(self.queue.len());
        self.queue.insert(at, ti);
        self.queue_selected = None;
    }

    pub(crate) fn queue_max_scroll(&self, l: &Layout) -> f32 {        (self.queue_display().len() as f32 * l.queue_row_h() - l.queue_list_h()).max(0.0)
    }

    /// 队列弹窗滚轮：同 wheel_grid，立即到位。
    pub(crate) fn wheel_queue(&mut self, dy: f32, max: f32) {
        self.queue_scroll = (self.queue_scroll + dy).clamp(0.0, max);
        self.queue_scroll_t = self.queue_scroll;
        self.scroll_hold = 12;
    }

    // ---- 队列持久化 ---------------------------------------------------

    /// 把当前队列与位置写进配置。`live_ms` 传界面上显示的位置（音频时钟或恢复值）。
    /// 存**路径**而不是下标：曲库重扫后下标会变，路径才稳定。
    pub(crate) fn persist_queue(&mut self, live_ms: u64) {
        // 按曲目续播：退出 / 隐藏到托盘 / 关闭时把当前曲的进度记进路径表
        if let Some(t) = self.current.and_then(|i| self.tracks.get(i)) {
            let (path, dur) = (t.path.clone(), t.duration);
            self.remember_position(&path, live_ms, dur);
        }
        self.cfg.queue = self.queue.iter()
            .filter_map(|&i| self.tracks.get(i))
            .map(|t| t.path.clone())
            .collect();
        self.cfg.queue_pos = self.current
            .and_then(|c| self.queue.iter().position(|&x| x == c))
            .unwrap_or(0);
        self.cfg.queue_ms = live_ms;
    }

    /// 从配置恢复队列与播放位置。必须在曲库扫描完成之后调用（要按路径映射回下标）。
    /// 恢复的是「停在哪里」而不是「自动开始播」——启动不该突然出声。
    pub(crate) fn restore_queue(&mut self) {
        if self.cfg.queue.is_empty() { return; }
        let mut q: Vec<usize> = Vec::with_capacity(self.cfg.queue.len());
        for p in &self.cfg.queue {
            if let Some(i) = self.tracks.iter().position(|t| &t.path == p) {
                q.push(i);
            }
        }
        // 路径转成下标后立刻释放：1000 首约 100KB，不该常驻
        self.cfg.queue = Vec::new();
        let ms = if self.cfg.resume_position { self.cfg.queue_ms } else { 0 };
        self.cfg.queue_ms = 0;
        if q.is_empty() {
            self.cfg.queue_pos = 0;
            return;
        }
        self.queue = q;
        let pos = self.cfg.queue_pos.min(self.queue.len() - 1);
        let ti = self.queue[pos];
        self.current = Some(ti);
        self.resume_ms = ms;
        self.prog_prev = None;
        self.prog_hold_until = 0;
        self.drag_slider = None;
        // 歌词也跟着恢复，否则底栏有歌名、沉浸页却是空的
        if let Some(t) = self.tracks.get(ti) {
            self.lrc = crate::lyrics::load_lrc(&t.path);
        }
    }

    /// 显示用的播放位置：音频时钟还没动（刚启动 / 恢复后未播）时回退到上次退出时的位置。
    pub(crate) fn queue_remove(&mut self, i: usize) {
        if i >= self.queue.len() { return; }
        self.queue.remove(i);
        // 下标会整体前移，落到已删除项上的高亮必须清掉，否则会指向别的歌
        if self.queue_selected == Some(i) || self.queue_selected == Some(self.queue.len()) {
            self.queue_selected = None;
        }
        if self.queue_drag == Some(i) { self.queue_drag = None; }
    }

    pub(crate) fn queue_clear(&mut self) {
        self.queue.clear();
        self.queue_selected = None;
        self.queue_drag = None;
        self.queue_scroll = 0.0;
        self.queue_scroll_t = 0.0;
    }

    /// Reshuffle the **queue**, not the visible list: the queue is what the user
    /// asked to play, and switching views must not silently replace it (playing
    /// 32 首搜索结果, then browsing 全部歌曲, used to turn the queue into 241 首).
    /// The current track is pulled to the front so flipping the mode on never
    /// jumps somewhere unrelated.
    pub(crate) fn rebuild_shuffle(&mut self) {
        let base = if self.queue.is_empty() { self.queue_source() } else { self.queue.clone() };
        let mut v = shuffled(base);
        if v.len() > 1 {
            if let Some(cur) = self.current {
                if let Some(p) = v.iter().position(|&x| x == cur) {
                    v.swap(0, p);
                }
            }
        }
        self.queue = v.clone();
        self.shuffle = v;
        self.shuffle_pos = 0;
    }

    /// Play-all: 用当前屏幕上的列表**整体覆盖**待播队列再从头播放。
    /// 搜索新歌手后点播放全部，旧队列必须被清掉，不能残留在后面。
    pub(crate) fn play_all(&mut self) -> Option<usize> {
        let v = self.visible_tracks();
        if v.is_empty() {
            return None;
        }
        if self.play_mode == PlayMode::Shuffle {
            let q = shuffled(v);
            self.queue = q.clone();
            self.shuffle = q;
        } else {
            self.queue = v;
            self.shuffle.clear();
        }
        self.shuffle_pos = 0;
        self.queue.first().copied()
    }

    /// 直接选中某个模式：重复选中同一模式不重置队列
    pub(crate) fn set_play_mode(&mut self, mode: PlayMode) {
        if self.play_mode == mode {
            return;
        }
        self.play_mode = mode;
        match self.play_mode {
            PlayMode::Shuffle => self.rebuild_shuffle(),
            PlayMode::Single => {
                // 单曲循环只改切歌行为，队列顺序不动
                self.shuffle.clear();
                self.shuffle_pos = 0;
            }
            PlayMode::Loop => {
                // 列表循环只改切歌行为：队列是用户选的歌，不能因为切换模式被整库顶掉
                self.shuffle.clear();
                self.shuffle_pos = 0;
            }
        }
    }

    pub(crate) fn shuffle_step(&mut self, forward: bool) -> Option<usize> {
        if self.play_mode != PlayMode::Shuffle || self.shuffle.is_empty() {
            return None;
        }
        let n = self.shuffle.len();
        let pos = if forward {
            (self.shuffle_pos + 1) % n
        } else {
            (self.shuffle_pos + n - 1) % n
        };
        self.shuffle_pos = pos;
        Some(self.shuffle[pos])
    }

    /// Picking a row by hand moves the queue pointer, so the next "next" keeps
    /// walking from where the user jumped to.
    pub(crate) fn sync_shuffle_pos(&mut self, ti: usize) {
        if self.play_mode != PlayMode::Shuffle {
            return;
        }
        if let Some(pos) = self.shuffle.iter().position(|&x| x == ti) {
            self.shuffle_pos = pos;
        }
    }
}
