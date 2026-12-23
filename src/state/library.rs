//! 见 `state/mod.rs`：本文件只放 `impl State` 的一个职责切面。
use super::*;

/// 多关键词 AND 匹配：每个词都要命中标题 / 歌手 / 专辑的原文字符串或拼音搜索串。
/// 拼音串在扫描期生成（全拼 + 连写 + 首字母），查询期只做包含比较。
pub(crate) fn track_matches(t: &Track, terms: &[&str]) -> bool {
    if terms.is_empty() { return true; }
    let title = t.title.to_lowercase();
    let artist = t.artist.to_lowercase();
    let album = t.album.to_lowercase();
    terms.iter().all(|term| {
        let term = term.trim();
        if term.is_empty() { return true; }
        title.contains(term) || artist.contains(term) || album.contains(term)
            || t.py.contains(term)
    })
}

#[cfg(test)]
mod tests {
    use super::track_matches;
    use crate::flac::Track;

    fn track() -> Track {
        Track {
            path: "C:/Music/daoxiang.flac".to_string(),
            title: "稻香".to_string(),
            artist: "周杰伦".to_string(),
            album: "魔杰座".to_string(),
            duration: 223,
            cover_offset: 0,
            cover_len: 0,
            album_idx: 0,
            gain: 0.0,
            rate: 44100,
            bits: 16,
            py: crate::pinyin_search::combined("稻香", "周杰伦", "魔杰座"),
            size: 0,
        }
    }

    #[test]
    fn multi_terms_are_anded_and_pinyin_matches() {
        let t = track();
        assert!(track_matches(&t, &["zhou", "xiang"]));
        assert!(track_matches(&t, &["zjl", "daoxiang"]));
        assert!(track_matches(&t, &["周杰伦"]));
        assert!(!track_matches(&t, &["zhou", "不存在"]));
    }
}

impl State {
    pub(crate) fn visible_tracks(&self) -> Vec<usize> {
        if !self.search_query.trim().is_empty() {
            return self.search_results().to_vec();
        }
        if self.view == View::Settings {
            return Vec::new();
        }
        if self.view == View::Albums {
            // 专辑总览的「播放全部」按专辑顺序把曲目摊平
            return self.album_order.iter()
                .filter_map(|&ai| self.albums.get(ai))
                .flat_map(|a| a.tracks.iter().copied())
                .collect();
        }
        if !self.order.is_empty() {
            return self.order.clone();
        }
        // 只有"整个本地音乐"才回退成全库；我喜欢/文件夹筛选为空就是空
        if matches!(self.view, View::Library | View::AllSongs) && self.folder_filter.is_none() {
            (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect()
        } else {
            Vec::new()
        }
    }

    /// True while the shuffled queue still describes the visible set.
    /// What the transport walks: exactly the rows the user can see.
    pub(crate) fn visible_track_seq(&self) -> Vec<usize> {
        if !self.search_query.trim().is_empty() {
            return self.search_results().to_vec();
        }
        self.rows.iter().map(|r| match r { Row::Track(ti) => *ti }).collect()
    }

    pub(crate) fn apply_search(&mut self, q: String) {
        if q == self.search_query {
            return;
        }
        self.search_query = q;
        self.rebuild_search();
        self.scroll_list = 0.0;
        self.scroll_list_t = 0.0;
    }

    /// Sidebar click: restrict the library (or every list) to one folder.
    pub(crate) fn clear_search(&mut self) {
        self.search_input.clear();
        self.apply_search(String::new());
        unsafe { edit_set_text(""); }
    }

    pub(crate) fn set_folder_filter(&mut self, dir: Option<String>) {
        self.folder_filter = dir;
        self.scroll_list = 0.0;
        self.scroll_list_t = 0.0;
        // the queue belonged to the old set; the next shuffle rebuilds it
        self.shuffle.clear();
        self.shuffle_pos = 0;
        // refresh_order re-queues when the set actually changed; doing it twice
        // here would reshuffle on every switch
        self.refresh_order();
    }

    /// Search always crosses folders - that is the point of it.
    /// 命中表由 `rebuild_search` 维护，这里只读。
    pub(crate) fn search_results(&self) -> &[usize] {
        &self.search_hits
    }

    fn rebuild_search(&mut self) {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            self.search_hits.clear();
            return;
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut v: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| self.is_alive(i) && track_matches(&self.tracks[i], &terms))
            .collect();
        let tr = &self.tracks;
        // 缓存键：以前比较函数里每次都 to_lowercase，n log n 次分配
        v.sort_by_cached_key(|&i| tr[i].title.to_lowercase());
        self.search_hits = v;
    }

    /// `!visible_tracks().is_empty()` 的零分配版本。表头「播放全部」的可点状态
    /// 和空态判断每帧都要问一次，原来那版每次 clone 一个全量 Vec。
    pub(crate) fn has_visible(&self) -> bool {
        if !self.search_query.trim().is_empty() {
            return !self.search_hits.is_empty();
        }
        if self.view == View::Settings { return false; }
        // 歌单总览 / 选择页没有"播放全部"：前者不是曲目列表，后者只会加歌
        if matches!(self.view, View::Playlists | View::PlaylistAdd(_)) { return false; }
        if self.view == View::Albums { return !self.album_order.is_empty(); }
        if !self.order.is_empty() { return true; }
        matches!(self.view, View::Library | View::AllSongs)
            && self.folder_filter.is_none() && !self.tracks.is_empty()
    }

    // ------------------------------------------------------------------
    // 自建歌单：增（新建 / 加歌）、删（删单 / 移出单曲）、改（重命名）、查（浏览 / 搜索）
    // ------------------------------------------------------------------

    /// A-Z bucket of a track (by title; sort has been removed).
    pub(crate) fn letter_of(&self, ti: usize) -> char {
        first_letter(&self.tracks[ti].title)
    }

    /// 重建列表行：排序已砍掉，列表固定按歌名平铺。
    /// `row_y` 存每行起始 y，所有滚动/命中/跳转都以它为准，不再假设行高恒定。
    pub(crate) fn rebuild_rows(&mut self) {
        let rh = crate::layout::list_row_h();
        self.rows.clear();
        self.row_y.clear();
        self.row_ord.clear();
        let mut y = 0.0f32;
        for (i, &ti) in self.order.iter().enumerate() {
            self.rows.push(Row::Track(ti));
            self.row_y.push(i as f32 * rh);
            self.row_ord.push(i as u32 + 1);
            y = (i as f32 + 1.0) * rh;
        }
        self.rows_h = y;
    }

    /// 行下标的起始 y（内容坐标）
    pub(crate) fn row_top(&self, i: usize) -> f32 {
        self.row_y.get(i).copied().unwrap_or(0.0)
    }

    /// 内容坐标 y 落在哪一行（二分；标题行也算一行）
    pub(crate) fn row_at(&self, y: f32) -> usize {
        match self.row_y.binary_search_by(|v| {
            v.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    /// 当前曲目在列表里的行下标
    pub(crate) fn row_of_track(&self, ti: usize) -> Option<usize> {
        self.rows.iter().position(|r| matches!(r, Row::Track(x) if *x == ti))
    }

    /// 把某首曲子的行滚进视口（上下各留 8px）。视口高度用绘制帧写下的
    /// `list_view_h`，行位置用 `row_y`（旧 play_at 用假窗口 1280×800 算，跳行会错位）。
    pub(crate) fn ensure_visible(&mut self, ti: usize) {
        let Some(row) = self.row_of_track(ti) else { return };
        let off = self.list_top_offset;
        let top = self.row_top(row) + off;
        let h = self.row_y.get(row + 1).copied()
            .map(|n| n - top)
            .unwrap_or_else(|| (self.rows_h - top).max(crate::layout::list_row_h()));
        let vh = if self.list_view_h > 1.0 { self.list_view_h } else { 600.0 };
        let mut v = self.scroll_list;
        if top < v {
            v = top - 8.0;
        } else if top + h > v + vh {
            v = top + h - vh + 8.0;
        }
        v = v.max(0.0);
        if v != self.scroll_list {
            self.scroll_list = v;
            self.scroll_list_t = v;
        }
    }

    /// 行下标 → 曲目下标
    pub(crate) fn track_at_row(&self, row: usize) -> Option<usize> {
        match self.rows.get(row) {
            Some(Row::Track(ti)) => Some(*ti),
            _ => None,
        }
    }

    /// 该字母在列表里对应的第一行
    pub(crate) fn row_of_letter(&self, c: char) -> Option<usize> {
        self.rows.iter().position(|r| match r { Row::Track(ti) => self.letter_of(*ti) == c })
    }

    /// 当前滚动位置对应的字母槽位（A-Z 栏高亮用）。
    /// 只做几何 + 数组索引，不跑拼音；绘制每帧调也没有可感知成本。
    pub(crate) fn letter_at_scroll(&self, l: &crate::layout::Layout) -> Option<usize> {
        if matches!(self.view, View::Queue | View::Settings) { return None; }
        // 列表：行表已按字母排好，找到滚动位置对应的行再取该行字母
        let max = (self.rows_h - l.list_view_h(self.view)).max(0.0);
        let scroll = self.scroll_list.clamp(0.0, max).round();
        let row = (scroll / l.row_h) as usize;
        match self.rows.get(row) {
            Some(Row::Track(ti)) => self.tracks.get(*ti)
                .map(|_| letter_slot(self.letter_of(*ti))),
            _ => None,
        }
    }

    pub(crate) fn album_letter(&self, ai: usize) -> char {
        // 专辑可能刚被重扫删掉，`album_order` 里的旧下标不再有效
        let Some(a) = self.albums.get(ai) else { return '#' };
        first_letter(&a.name)
    }

    /// A-Z 栏的可用性：跟着 `order` / `album_order` 走，视图一变就重算。
    fn rebuild_az(&mut self) {
        let mut avail = [false; 27];
        // 歌单页不提供 A-Z 跳转（顺序是用户自己排的，按字母跳会打乱阅读）
        if matches!(self.view, View::Playlists | View::Playlist(_) | View::PlaylistAdd(_)
                                | View::Settings | View::Queue) {
            self.az = avail;
            return;
        }
        if self.view == View::Albums {
            for i in 0..self.album_order.len() {
                avail[letter_slot(self.album_letter(self.album_order[i]))] = true;
            }
        } else {
            for i in 0..self.order.len() {
                avail[letter_slot(self.letter_of(self.order[i]))] = true;
            }
        }
        self.az = avail;
    }

    /// 侧栏文件夹分组的只读视图。数据由 `rebuild_folders` 在 `refresh_order` 里备好，
    /// 绘制与命中都读这一份，不再各算一遍。
    pub(crate) fn folder_groups(&self) -> &[(String, String, Vec<usize>)] {
        &self.folders
    }

    /// Group the library by parent directory - straight from the in-memory
    /// track list, no second index to keep in sync.
    /// Returns (full dir, display name, track indices) sorted by folder name.
    fn rebuild_folders(&mut self) {
        let mut slot: HashMap<String, usize> = HashMap::new();
        let mut groups: Vec<(String, String, Vec<usize>)> = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            if !self.is_alive(i) {
                continue;
            }
            let dir = Path::new(&t.path)
                .parent()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            let g = match slot.get(&dir) {
                Some(&g) => g,
                None => {
                    let name = Path::new(&dir)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| dir.clone());
                    groups.push((dir.clone(), name, Vec::new()));
                    let g = groups.len() - 1;
                    slot.insert(dir, g);
                    g
                }
            };
            groups[g].2.push(i);
        }

        let tr = &self.tracks;
        for g in groups.iter_mut() {
            g.2.sort_by_cached_key(|&i| {
                let t = &tr[i];
                (first_letter(&t.title), t.title.to_lowercase())
            });
        }
        groups.sort_by_key(|a| a.1.to_lowercase());
        self.folders = groups;
    }

    /// 槽位是否仍指向一首存在的歌。越界一律当死亡处理（旧索引不该让我们 panic）。
    pub(crate) fn is_alive(&self, i: usize) -> bool {
        self.alive.get(i).copied().unwrap_or(false)
    }

    /// 曲库真实曲目数（不含已删除的槽位）。绘制计数用它，不要用 `tracks.len()`。
    pub(crate) fn alive_count(&self) -> usize {
        self.alive.iter().filter(|b| **b).count()
    }

    /// 追加一首歌并维护 `alive`。所有新增曲目都必须走这里。
    pub(crate) fn push_track(&mut self, t: Track) {
        self.tracks.push(t);
        self.alive.push(true);
    }

    pub(crate) fn album_of_current(&self) -> Option<usize> {
        self.current.and_then(|i| self.tracks.get(i)).map(|t| t.album_idx)
    }

    pub(crate) fn album_key_of_idx(&self, ai: usize) -> Option<u64> {
        self.albums.get(ai).map(|a| a.key)
    }

    /// Rebuild the row order for the current view, applying the sort key.
    pub(crate) fn refresh_order(&mut self) {
        let mut v: Vec<usize> = match self.view {
            View::Library => match &self.folder_filter {
                Some(dir) => (0..self.tracks.len())
                    .filter(|&i| self.is_alive(i) && dir_of(&self.tracks[i].path) == *dir)
                    .collect(),
                None => (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            },
            // 全部歌曲与「歌手」是同一份曲目列表（歌手页后续重写）
            View::AllSongs | View::Artists =>
                (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            View::Artist(ai) => self.artist_groups.get(ai)
                .map(|g| g.1.clone()).unwrap_or_default(),
            // 专辑总览的行由 album_order 决定，这里没有"歌曲行"
            View::Albums => Vec::new(),
            // 队列页显示真实待播顺序，不再重排，否则和"下一首"不一致
            View::Queue => self.queue.clone(),
            // 歌单总览没有"歌曲行"；添加页列出整个曲库（整行点一下就能加）
            View::Playlists => Vec::new(),
            View::PlaylistAdd(_) => (0..self.tracks.len()).filter(|&i| self.is_alive(i)).collect(),
            // 歌单按用户添加顺序显示，不排序：排序会打乱用户自己排好的顺序
            View::Playlist(pi) => {
                let paths = self.cfg.playlists.get(pi).map(|p| p.tracks.clone())
                    .unwrap_or_default();
                let index: std::collections::HashMap<&str, usize> = self.tracks
                    .iter().enumerate().map(|(i, t)| (t.path.as_str(), i)).collect();
                let mut v: Vec<usize> = paths.iter()
                    .filter_map(|p| index.get(p.as_str()).copied()).collect();
                let fq = self.pl_filter.trim().to_lowercase();
                if !fq.is_empty() {
                    let terms: Vec<&str> = fq.split_whitespace().collect();
                    v.retain(|&ti| track_matches(&self.tracks[ti], &terms));
                }
                v
            }
            View::Album(ai) => self.albums.get(ai).map(|a| a.tracks.clone()).unwrap_or_default(),
            View::Settings => Vec::new(),
        };
        // 队列顺序即待播顺序、歌单顺序是用户自己排的，都不参与排序
        if self.view != View::Queue && !matches!(self.view, View::Playlist(_)) {
            let tr = &self.tracks;
            v.sort_by_cached_key(|&i| {
                let t = &tr[i];
                (first_letter(&t.title), t.title.to_lowercase())
            });
        }
        self.order = v;
        self.rebuild_rows();
        self.hover_row = None;
        self.rebuild_album_order();
        self.rebuild_az();
        self.rebuild_folders();
        self.rebuild_artists();
        // 曲库重扫/视图切换都会改到命中集合，这里统一重算一次
        self.rebuild_search();
        // 队列只由「从某个列表开始播放」决定；切视图 / 改搜索都不动它
    }

    pub(crate) fn rebuild_album_order(&mut self) {        let mut v: Vec<usize> = (0..self.albums.len()).collect();
        if let Some(dir) = &self.folder_filter {
            v.retain(|&ai| {
                self.albums[ai]
                    .tracks
                    .iter()
                    .any(|&ti| dir_of(&self.tracks[ti].path) == *dir)
            });
        }
        let al = &self.albums;
        v.sort_by(|&a, &b| {
            let (aa, ab) = (&al[a], &al[b]);
            aa.name.to_lowercase().cmp(&ab.name.to_lowercase())
        });
        self.album_order = v;
    }

    /// 按歌手分组（归一化歌手名 → 曲目下标），刷新时重建。
    pub(crate) fn rebuild_artists(&mut self) {
        let mut map: HashMap<String, Vec<usize>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for i in 0..self.tracks.len() {
            if !self.is_alive(i) { continue; }
            let name = norm_artist(&self.tracks[i].artist);
            if !map.contains_key(&name) { order.push(name.clone()); }
            map.entry(name).or_default().push(i);
        }
        order.sort_by_key(|n| (first_letter(n), n.to_lowercase()));
        self.artist_groups = order.into_iter()
            .map(|n| { let v = map.remove(&n).unwrap_or_default(); (n, v) })
            .collect();
    }

    pub(crate) fn set_view(&mut self, v: View) {
        if self.view != v {
            // 离开 / 切换歌单页：页内筛选词清空，避免下一张歌单被旧词过滤
            if matches!(self.view, View::Playlist(_)) || matches!(v, View::Playlist(_)) {
                self.pl_filter.clear();
                unsafe { crate::search_edit::pl_edit_set_text(""); }
            }
            // 记录导航历史，顶栏返回 / 前进可用
            self.hist_back.push(self.view);
            self.hist_fwd.clear();
            if self.hist_back.len() > 64 { self.hist_back.remove(0); }
            // 换视图 = 一次页面过渡：淡入动画从这里起算（§2.3.3）
            self.anim_page_at = crate::anim::now_ms();
            // 设置子页面回到根列表：从别处再进设置时不会停在上次的子页
            if v == View::Settings {
                self.settings_page = 0;
                self.scroll_list = 0.0;
                self.scroll_list_t = 0.0;
            }
            // the folder filter belongs to 本地音乐; the other lists are global.
            // Album pages keep it so going "back" returns to the same folder.
            if matches!(v, View::AllSongs | View::Artists
                           | View::Albums | View::Queue | View::Playlists
                           | View::Playlist(_) | View::PlaylistAdd(_)
                           | View::Artist(_)) {
                self.folder_filter = None;
            }
            self.view = v;
            self.selected = None;
            // 换页即丢弃选区：跨页残留会让人误以为"还有别的歌被选中"
            self.sel_clear();
            // 换视图从顶部开始，和主流播放器一致；也让旧偏移不会留在新列表上
            self.scroll_list = 0.0;
            self.scroll_list_t = 0.0;
            self.refresh_order();
        }
    }

    /// 顶栏返回：回到上一个视图。
    pub(crate) fn nav_back(&mut self) {
        if let Some(v) = self.hist_back.pop() {
            self.hist_fwd.push(self.view);
            if matches!(self.view, View::Playlist(_)) || matches!(v, View::Playlist(_)) {
                self.pl_filter.clear();
                unsafe { crate::search_edit::pl_edit_set_text(""); }
            }
            self.view = v;
            self.anim_page_at = crate::anim::now_ms();
            self.scroll_list = 0.0;
            self.scroll_list_t = 0.0;
            self.refresh_order();
        }
    }

    /// 顶栏前进。
    pub(crate) fn nav_forward(&mut self) {
        if let Some(v) = self.hist_fwd.pop() {
            self.hist_back.push(self.view);
            if matches!(self.view, View::Playlist(_)) || matches!(v, View::Playlist(_)) {
                self.pl_filter.clear();
                unsafe { crate::search_edit::pl_edit_set_text(""); }
            }
            self.view = v;
            self.anim_page_at = crate::anim::now_ms();
            self.scroll_list = 0.0;
            self.scroll_list_t = 0.0;
            self.refresh_order();
        }
    }

    /// 时间驱动的追赶（§2.3.4）：目标 `target` 变了就从当前值重新起算，
    /// 否则按时长 `dur` 从起点插到目标。返回 true = 还没跑完。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn kill_tracks_by_path(&mut self, gone: &HashSet<String>) -> bool {
        if gone.is_empty() {
            return false;
        }
        let mut killed = 0usize;
        for i in 0..self.tracks.len() {
            if !self.is_alive(i) || !gone.contains(&self.tracks[i].path) {
                continue;
            }
            self.alive[i] = false;
            // 清空重字段：槽位壳只占几十字节，字符串内存立刻还回去。
            // `path` 也清空 —— 之后任何按路径查找都不会再命中这个槽位。
            let t = &mut self.tracks[i];
            t.path.clear();
            t.title.clear();
            t.artist.clear();
            t.album.clear();
            t.py.clear();
            t.cover_offset = 0;
            t.cover_len = 0;
            t.gain = 0.0;
            killed += 1;
        }
        if killed == 0 {
            return false;
        }

        let lost = self.current.is_some_and(|i| !self.is_alive(i));
        // 只摘死亡项，顺序与下标都不变
        let alive = &self.alive;
        let live = |i: &usize| alive.get(*i).copied().unwrap_or(false);
        self.queue.retain(live);
        self.shuffle.retain(live);
        self.sel.retain(live);
        self.current = self.current.filter(|&i| live(&i));
        self.selected = self.selected.filter(|&i| live(&i));
        self.sel_anchor = self.sel_anchor.filter(|&i| live(&i));
        self.ctx = self.ctx.filter(|(i, _, _)| live(i));
        self.last_click = self.last_click.filter(|(i, _)| live(i));
        if self.shuffle_pos >= self.shuffle.len() {
            self.shuffle_pos = 0;
        }

        // 位置型交互态（悬停/按下/拖拽）删完就不知道指谁了，一律清空
        self.queue_hover = None;
        self.queue_pressed = None;
        self.queue_drag = None;
        self.queue_drop = 0;
        self.queue_selected = None;
        self.pressed_row = None;

        lost
    }
}
