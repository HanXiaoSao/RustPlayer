//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

/// 规范化并校验歌单名：去首尾空白、连续空白折叠为单个空格、≤32 字符。
pub(crate) fn normalize_playlist_name(raw: &str) -> Result<String, &'static str> {
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return Err("请输入歌单名称");
    }
    if normalized.chars().count() > 32 {
        return Err("歌单名称请控制在 32 个字符内");
    }
    Ok(normalized)
}

impl State {
    pub(crate) fn playlist_name(&self, pi: usize) -> &str {
        self.cfg.playlists.get(pi).map(|p| p.name.as_str()).unwrap_or("")
    }

    /// 新建一个空歌单并返回下标；名字自动避开重名，主题色按数量轮换
    pub(crate) fn new_playlist(&mut self) -> usize {
        let mut n = self.cfg.playlists.len() + 1;
        let name = loop {
            let cand = format!("我的歌单 {}", n);
            if !self.cfg.playlists.iter().any(|p| p.name.eq_ignore_ascii_case(&cand)) { break cand; }
            n += 1;
        };
        let tone = (self.cfg.playlists.len() % 5) as u8;
        self.cfg.playlists.push(crate::config::Playlist { name, tracks: Vec::new(), tone });
        let pi = self.cfg.playlists.len() - 1;
        self.cfg.save();
        pi
    }

    pub(crate) fn delete_playlist(&mut self, pi: usize) {
        if pi >= self.cfg.playlists.len() { return; }
        self.cfg.playlists.remove(pi);
        self.cfg.save();
        // 视图正停在被删的歌单上时退回总览；后面的下标整体前移
        match self.view {
            View::Playlist(x) if x == pi => self.view = View::Playlists,
            View::Playlist(x) if x > pi => self.view = View::Playlist(x - 1),
            View::PlaylistAdd(x) if x == pi => self.view = View::Playlists,
            View::PlaylistAdd(x) if x > pi => self.view = View::PlaylistAdd(x - 1),
            _ => {}
        }
        self.hover_pl = None;
        self.refresh_order();
    }

    /// 重命名：名称先规范化，忽略大小写查重（排除自身）。返回给 Toast 用的提示。
    pub(crate) fn rename_playlist(&mut self, pi: usize, raw: &str) -> Result<(), &'static str> {
        if pi >= self.cfg.playlists.len() { return Err("这个歌单已经不在了"); }
        let name = normalize_playlist_name(raw)?;
        if self.cfg.playlists.iter().enumerate()
            .any(|(i, p)| i != pi && p.name.eq_ignore_ascii_case(&name)) {
            return Err("已经有一个同名歌单，换个名称吧");
        }
        if self.cfg.playlists[pi].name == name { return Ok(()); }
        self.cfg.playlists[pi].name = name;
        self.cfg.save();
        Ok(())
    }

    /// 歌单详情页筛选词：只过滤显示，不改歌单里保存的曲目
    pub(crate) fn set_pl_filter(&mut self, q: String) {
        if self.pl_filter == q { return; }
        self.pl_filter = q;
        self.scroll_list = 0.0;
        self.scroll_list_t = 0.0;
        self.refresh_order();
    }

    /// 歌单页底部总时长（按当前可见曲目累加，筛选时同步反映筛选结果）
    pub(crate) fn playlist_visible_secs(&self) -> u32 {
        self.order.iter().filter_map(|&ti| self.tracks.get(ti)).map(|t| t.duration).sum()
    }

    /// 歌单里存活曲目按加入顺序的下标表（随机播放 / 播放全部都基于它）
    fn playlist_indices(&self, pi: usize) -> Vec<usize> {
        let Some(pl) = self.cfg.playlists.get(pi) else { return Vec::new() };
        let mut v = Vec::with_capacity(pl.tracks.len());
        for p in &pl.tracks {
            if let Some(i) = self.tracks.iter().position(|t| &t.path == p) {
                if self.is_alive(i) { v.push(i); }
            }
        }
        v
    }

    /// 播放整个歌单：忽略页内筛选词，按加入顺序覆盖队列并播放第一首。
    pub(crate) fn play_playlist(&mut self, pi: usize) -> Option<usize> {
        let v = self.playlist_indices(pi);
        if v.is_empty() { return None; }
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

    /// 随机播放整个歌单：把歌单完整曲目洗牌成队列，切到随机模式并返回第一首。
    /// 不受页内筛选词影响（随机播放的是整张歌单）。
    pub(crate) fn shuffle_playlist(&mut self, pi: usize) -> Option<usize> {
        let v = self.playlist_indices(pi);
        if v.is_empty() { return None; }
        let q = shuffled(v);
        self.queue = q.clone();
        self.shuffle = q;
        self.shuffle_pos = 0;
        self.play_mode = PlayMode::Shuffle;
        self.cfg.play_mode = "shuffle".to_string();
        self.cfg.save();
        self.queue.first().copied()
    }

    /// 「添加歌曲」页点行尾图标：不在就加入、已在就移出
    pub(crate) fn toggle_playlist(&mut self, pi: usize, ti: usize) {
        let Some(path) = self.tracks.get(ti).map(|t| t.path.clone()) else { return };
        let Some(pl) = self.cfg.playlists.get_mut(pi) else { return };
        match pl.tracks.iter().position(|x| x == &path) {
            Some(pos) => { pl.tracks.remove(pos); }
            None => { pl.tracks.push(path); }
        }
        self.cfg.save();
        // 歌单页正在显示它，行要立刻增删
        if matches!(self.view, View::Playlist(x) if x == pi) {
            self.refresh_order();
        }
    }

    /// 歌单页点行尾 ×：只移出，不切换
    pub(crate) fn remove_from_playlist(&mut self, pi: usize, ti: usize) {
        let Some(path) = self.tracks.get(ti).map(|t| t.path.clone()) else { return };
        let Some(pl) = self.cfg.playlists.get_mut(pi) else { return };
        if let Some(pos) = pl.tracks.iter().position(|x| x == &path) {
            pl.tracks.remove(pos);
            self.cfg.save();
            self.refresh_order();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_playlist_name;

    #[test]
    fn playlist_name_is_normalized_and_validated() {
        assert_eq!(normalize_playlist_name("  深夜\t驾驶  ").unwrap(), "深夜 驾驶");
        assert_eq!(normalize_playlist_name("   "), Err("请输入歌单名称"));
        assert!(normalize_playlist_name(&"歌".repeat(33)).is_err());
        assert!(normalize_playlist_name(&"歌".repeat(32)).is_ok());
    }
}
