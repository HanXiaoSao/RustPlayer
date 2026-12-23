//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

/// 无专辑标签（合并进「未知专辑」）的曲目，按路径单独生成封面 key，
/// 避免多首不同歌共用第一张封面。
fn track_cover_key(path: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in b"track-cover\0".iter().chain(path.as_bytes()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ 0x9E37_79B9_7F4A_7C15
}

/// 按扩展名粗判无损（FLAC / WAV；M4A 无法仅凭扩展名区分 AAC/ALAC）
fn lossless_path(path: &str) -> bool {
    matches!(std::path::Path::new(path).extension().and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("flac") | Some("wav"))
}

impl State {
    /// 某首曲目应使用的封面 key：正常专辑共享专辑 key；
    /// 多首并在一起的「未知专辑」改用单曲独立 key，无封面则返回 None。
    pub(crate) fn cover_key_for_track(&self, ti: usize) -> Option<u64> {
        let t = self.tracks.get(ti)?;
        let a = self.albums.get(t.album_idx);
        if a.is_some_and(|a| a.name == "未知专辑" && a.tracks.len() > 1) {
            return (t.cover_len > 0 && t.cover_len <= Self::COVER_BYTES_MAX)
                .then(|| track_cover_key(&t.path));
        }
        self.album_key_of_idx(t.album_idx)
    }

    fn cover_source(&self, album: u64) -> Option<&Track> {
        if let Some(a) = self.albums.iter().find(|a| a.key == album) {
            let lens: Vec<u32> = a.tracks.iter()
                .map(|&ti| self.tracks.get(ti).map(|t| t.cover_len).unwrap_or(0))
                .collect();
            let pick = first_cover_index(&lens, Self::COVER_BYTES_MAX)?;
            return self.tracks.get(a.tracks[pick]);
        }
        // 单曲独立 key：按路径哈希找回源曲目
        self.tracks.iter().find(|t| {
            t.cover_len > 0 && t.cover_len <= Self::COVER_BYTES_MAX
                && track_cover_key(&t.path) == album
        })
    }

    /// 歌手头像来源：取该歌手任一曲目里第一张可用的内嵌封面（复用封面缓存）。
    /// 全部没有封面时返回 None，界面退回渐变 + 首字母。
    pub(crate) fn artist_cover_key(&self, ai: usize) -> Option<u64> {
        let idxs = &self.artist_groups.get(ai)?.1;
        for &ti in idxs {
            let Some(t) = self.tracks.get(ti) else { continue };
            let has_cover = self.albums.get(t.album_idx).is_some_and(|a| {
                a.tracks.iter().any(|&x| {
                    self.tracks.get(x)
                        .is_some_and(|tr| tr.cover_len > 0 && tr.cover_len <= Self::COVER_BYTES_MAX)
                })
            });
            if has_cover {
                if let Some(k) = self.cover_key_for_track(ti) {
                    return Some(k);
                }
            }
        }
        None
    }

    /// 曲目列表行用的封面（按曲目自身封面 key 查缓存）。
    pub(crate) fn track_cover(&self, ti: usize) -> Option<&crate::render::cover::Cover> {
        let key = self.cover_key_for_track(ti)?;
        self.cache.covers.get(&key)
    }

    /// 网格页筛选：全部 / 无损 / 有封面
    pub(crate) fn album_pass(&self, ai: usize) -> bool {
        let Some(a) = self.albums.get(ai) else { return false };
        match self.grid_filter {
            1 => a.tracks.iter().any(|&ti| {
                self.tracks.get(ti).is_some_and(|t| lossless_path(&t.path))
            }),
            2 => a.tracks.iter().any(|&ti| {
                self.tracks.get(ti).is_some_and(|t| t.cover_len > 0)
            }),
            _ => true,
        }
    }

    pub(crate) fn artist_pass(&self, ai: usize) -> bool {
        let Some(g) = self.artist_groups.get(ai) else { return false };
        match self.grid_filter {
            1 => g.1.iter().any(|&ti| {
                self.tracks.get(ti).is_some_and(|t| lossless_path(&t.path))
            }),
            2 => g.1.iter().any(|&ti| {
                self.tracks.get(ti).is_some_and(|t| t.cover_len > 0)
            }),
            _ => true,
        }
    }

    pub(crate) fn visible_album_order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.album_order.iter().copied()
            .filter(|&i| self.album_pass(i)).collect();
        if self.grid_sort == 1 {
            v.sort_by_key(|&i| std::cmp::Reverse(self.albums.get(i).map(|a| a.tracks.len()).unwrap_or(0)));
        }
        v
    }

    pub(crate) fn visible_artist_order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.artist_groups.len())
            .filter(|&i| self.artist_pass(i)).collect();
        if self.grid_sort == 1 {
            v.sort_by_key(|&i| std::cmp::Reverse(self.artist_groups.get(i).map(|g| g.1.len()).unwrap_or(0)));
        }
        v
    }

    /// 收解码结果、按 want 释放、按缺口派活——封面内存唯一的创建/释放入口。
    pub(crate) fn sync_covers(&mut self, rx: &Receiver<CoverDone>, tx: &Sender<CoverJob>) {
        while let Ok(done) = rx.try_recv() {
            if done.gen != self.cache.cover_gen { continue; }
            self.cache.pending.remove(&(done.album, done.px));
            if done.pix.is_empty() {
                // 记一笔，坏文件不要每帧重试
                self.cache.failed.insert((done.album, done.px));
                continue;
            }
            if !self.cache.want.contains(&done.album) { continue; }
            if let Some(c) = unsafe { Cover::new(done.pix, self.cache.seq, done.px) } {
                self.cache.seq += 1;
                self.cache.covers.insert(done.album, c);
            }
        }

        // 1) 主角封面：want 之外立刻释放
        let stale: Vec<u64> = self.cache.covers.keys().copied()
            .filter(|k| !self.cache.want.contains(k)).collect();
        for k in stale {
            if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        // 滚动未停时不派新活：解码会和 UI 抢 CPU，滚动优先于填充。
        if (self.scroll_list - self.scroll_list_t).abs() > 0.5 { return; }

        // 2) 派活：只派主角封面
        let mut hero_busy = self.cache.pending.len();
        for i in 0..self.cache.want.len() {
            if hero_busy >= Self::COVER_PENDING_MAX { break; }
            let ai = self.cache.want[i];
            if self.cache.covers.contains_key(&ai)
                || self.cache.pending.contains(&(ai, crate::render::gfx::COVER_PX))
                || self.cache.failed.contains(&(ai, crate::render::gfx::COVER_PX)) { continue; }
            let Some((path, offset, len)) = self.cover_source(ai)
                .map(|t| (t.path.clone(), t.cover_offset, t.cover_len)) else { continue; };
            self.cache.pending.insert((ai, crate::render::gfx::COVER_PX));
            hero_busy += 1;
            let _ = tx.send(CoverJob {
                album: ai, path, offset, len, gen: self.cache.cover_gen,
                px: crate::render::gfx::COVER_PX,
            });
        }
    }

    /// 重扫后把磁盘上已经不存在的文件标记为删除。
    ///
    /// **不移动任何下标**：只把 `alive[i]` 置 false 并清空重字段。其余引用
    /// （`current` / `queue` / `sel` / `ctx` …）只需摘掉死亡项，
    /// 因此永远不会指到别的歌。真正回收发生在 `reload_library` 与下次启动。
    ///
    /// 返回 `true` = 当前播放的曲目被删掉了，调用方负责停掉音频。
    /// 派生表（`order` / `rows` / `albums` / `artists` / `folders` / `az` /
    /// `search_hits` / `album_order`）不在这里重建：调用方随后走
    /// `rebuild_albums` + `refresh_order`。
    pub(crate) fn compact_covers(&mut self) {
        // 隐藏 / 最小化：只留当前曲目的封面（底栏与恢复时要用）。
        let keep = self.current.and_then(|ti| self.cover_key_for_track(ti));
        let stale: Vec<u64> = self.cache.covers.keys().copied()
            .filter(|k| Some(*k) != keep).collect();
        for k in stale {
            if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        self.cache.pending.clear();
    }

    pub(crate) fn dispose_all(&mut self) {
        for (_, mut c) in self.cache.covers.drain() { unsafe { c.dispose(); } }
        self.cache.pending.clear();
    }
}
