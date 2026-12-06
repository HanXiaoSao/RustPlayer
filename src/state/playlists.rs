//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

impl State {
    pub(crate) fn playlist_name(&self, pi: usize) -> &str {
        self.cfg.playlists.get(pi).map(|p| p.name.as_str()).unwrap_or("")
    }

    /// 新建一个空歌单并返回下标；名字自动避开重名
    pub(crate) fn new_playlist(&mut self) -> usize {
        let mut n = self.cfg.playlists.len() + 1;
        let name = loop {
            let cand = format!("我的歌单 {}", n);
            if !self.cfg.playlists.iter().any(|p| p.name == cand) { break cand; }
            n += 1;
        };
        self.cfg.playlists.push(crate::config::Playlist { name, tracks: Vec::new() });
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

    pub(crate) fn rename_playlist(&mut self, pi: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() || pi >= self.cfg.playlists.len() { return; }
        if self.cfg.playlists[pi].name == name { return; }
        self.cfg.playlists[pi].name = name.to_string();
        self.cfg.save();
    }

    /// 这首歌是否已在歌单里（命中「添加歌曲」页的 ＋ / ✓ 图标）
    pub(crate) fn in_playlist(&self, pi: usize, ti: usize) -> bool {
        let Some(t) = self.tracks.get(ti) else { return false };
        self.cfg.playlists.get(pi).is_some_and(|p| p.tracks.iter().any(|x| x == &t.path))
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
