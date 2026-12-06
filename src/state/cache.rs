//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

impl State {
    fn cover_source(&self, album: u64) -> Option<&Track> {
        let a = self.albums.iter().find(|a| a.key == album)?;
        // 「未知专辑」把大量无标签文件并成一组：拿其中一首的封面当整组封面，
        // 会在列表里重复几十次，看着就像坏图。只有组内仅剩一首时才用它自己的。
        if a.name == "未知专辑" && a.tracks.len() > 1 { return None; }
        let lens: Vec<u32> = a.tracks.iter()
            .map(|&ti| self.tracks.get(ti).map(|t| t.cover_len).unwrap_or(0))
            .collect();
        let pick = first_cover_index(&lens, Self::COVER_BYTES_MAX)?;
        self.tracks.get(a.tracks[pick])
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
            let thumb = done.px == crate::render::gfx::THUMB_PX;
            let wanted = if thumb {
                self.cache.want_thumb.contains(&done.album)
            } else {
                self.cache.want.contains(&done.album)
            };
            if !wanted { continue; }
            if let Some(c) = unsafe { Cover::new(done.pix, self.cache.seq, done.px) } {
                self.cache.seq += 1;
                if thumb {
                    self.cache.thumbs.insert(done.album, c);
                } else {
                    self.cache.covers.insert(done.album, c);
                }
            }
        }

        // 1) 主角封面：want 之外立刻释放
        let stale: Vec<u64> = self.cache.covers.keys().copied()
            .filter(|k| !self.cache.want.contains(k)).collect();
        for k in stale {
            if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        // 2) 行封面：先释放不在 want 的，超上限再从最老开始淘汰
        let stale: Vec<u64> = self.cache.thumbs.keys().copied()
            .filter(|k| !self.cache.want_thumb.contains(k)).collect();
        for k in stale {
            if let Some(mut c) = self.cache.thumbs.remove(&k) { unsafe { c.dispose(); } }
        }
        if self.cache.thumbs.len() > Self::THUMB_MAX {
            let mut outside: Vec<(u64, usize)> = self.cache.thumbs.iter()
                .map(|(k, c)| (*k, c.id)).collect();
            outside.sort_by_key(|&(_, id)| id);
            let excess = self.cache.thumbs.len() - Self::THUMB_MAX;
            for (k, _) in outside.into_iter().take(excess) {
                if let Some(mut c) = self.cache.thumbs.remove(&k) { unsafe { c.dispose(); } }
            }
        }

        // 滚动未停时不派新活：解码会和 UI 抢 CPU，滚动优先于填充。
        if (self.scroll_list - self.scroll_list_t).abs() > 0.5 { return; }

        // 3) 派活：主角与行封面分别限流
        let mut hero_busy = 0usize;
        let mut thumb_busy = 0usize;
        for &(_, px) in self.cache.pending.iter() {
            if px == crate::render::gfx::THUMB_PX { thumb_busy += 1; } else { hero_busy += 1; }
        }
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
        for i in 0..self.cache.want_thumb.len() {
            if thumb_busy >= Self::THUMB_PENDING_MAX { break; }
            let ai = self.cache.want_thumb[i];
            if self.cache.thumbs.contains_key(&ai)
                || self.cache.pending.contains(&(ai, crate::render::gfx::THUMB_PX))
                || self.cache.failed.contains(&(ai, crate::render::gfx::THUMB_PX)) { continue; }
            let Some((path, offset, len)) = self.cover_source(ai)
                .map(|t| (t.path.clone(), t.cover_offset, t.cover_len)) else { continue; };
            self.cache.pending.insert((ai, crate::render::gfx::THUMB_PX));
            thumb_busy += 1;
            let _ = tx.send(CoverJob {
                album: ai, path, offset, len, gen: self.cache.cover_gen,
                px: crate::render::gfx::THUMB_PX,
            });
        }
    }

    /// 重扫后把磁盘上已经不存在的文件标记为删除。
    ///
    /// **不移动任何下标**：只把 `alive[i]` 置 false 并清空重字段。其余引用
    /// （`current` / `queue` / `recent` / `sel` / `ctx` …）只需摘掉死亡项，
    /// 因此永远不会指到别的歌。真正回收发生在 `reload_library` 与下次启动。
    ///
    /// 返回 `true` = 当前播放的曲目被删掉了，调用方负责停掉音频。
    /// 派生表（`order` / `rows` / `albums` / `artists` / `folders` / `az` /
    /// `search_hits` / `album_order`）不在这里重建：调用方随后走
    /// `rebuild_albums` + `refresh_order`。
    pub(crate) fn compact_covers(&mut self) {
        // 隐藏 / 最小化：只留当前专辑的 160px 封面（底栏与恢复时要用），
        // 行封面全部释放（列表不可见，回来再按需解码）。
        let keep = self.album_of_current().and_then(|ai| self.album_key_of_idx(ai));
        let stale: Vec<u64> = self.cache.covers.keys().copied()
            .filter(|k| Some(*k) != keep).collect();
        for k in stale {
            if let Some(mut c) = self.cache.covers.remove(&k) { unsafe { c.dispose(); } }
        }
        for (_, mut c) in self.cache.thumbs.drain() { unsafe { c.dispose(); } }
        self.cache.pending.clear();
    }

    pub(crate) fn dispose_all(&mut self) {
        for (_, mut c) in self.cache.covers.drain() { unsafe { c.dispose(); } }
        for (_, mut c) in self.cache.thumbs.drain() { unsafe { c.dispose(); } }
        self.cache.pending.clear();
    }
}
