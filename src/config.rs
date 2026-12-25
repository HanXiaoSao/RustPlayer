//! Persistent settings: `%APPDATA%\RustPlayer\config.json`
//!
//! No serde, no extra crate: the file is a flat object of bools, numbers, one
//! nested rect and one array of strings, so a small hand-written reader is
//! enough and keeps the build dependency list untouched. Corrupt or missing
//! files fall back to defaults instead of failing to start.

use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
pub struct WindowBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// 用户自建歌单：名字唯一（忽略大小写），曲目存绝对路径，
/// 和 `liked` 一样能扛住重扫后的下标变化。
#[derive(Clone, Debug)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<String>,
    /// 5 色主题色下标（0..5），新建时按现有数量轮换
    pub tone: u8,
}

/// 按曲目保存的播放进度（毫秒），用于断点续播。
#[derive(Clone, Debug)]
pub struct TrackPos {
    pub path: String,
    pub ms: u64,
}

/// 全局快捷键绑定（action 0..6 见 `hotkeys::ACTIONS`）
#[derive(Clone, Debug)]
pub struct HotkeyCfg {
    pub action: u8,
    pub binding: String,
}

/// 播放次数统计：只存「路径 + 次数」，曲目名在展示时从曲库反查，
/// 这样改了标签也不会让统计失真。
#[derive(Clone, Debug)]
pub struct PlayStat {
    pub path: String,
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub dark: bool,
    pub volume: f32,
    pub window: Option<WindowBox>,
    pub maximized: bool,
    /// sidebar folder list expanded? remembered across runs
    pub folders_open: bool,
    /// sidebar playlist list expanded? remembered across runs
    pub playlists_open: bool,
    /// 播放模式："loop"（默认）/ "single" / "shuffle"；旧值 "sequential" 读入时归为 loop
    pub play_mode: String,
    /// music folders scanned on every start; the library lives here, not in a DB
    pub folders: Vec<String>,
    /// 自建歌单；名字与曲目都持久化，删除即从文件里消失
    pub playlists: Vec<Playlist>,
    /// 播放次数（最多 50 条，按次数排序后截断）
    pub plays: Vec<PlayStat>,
    /// 上次退出时的待播队列（存路径，恢复时映射回下标）
    pub queue: Vec<String>,
    /// 上次播放到队列里的第几首
    pub queue_pos: usize,
    /// 上次播放位置（毫秒）：恢复后显示它，真正开始播放时归零
    pub queue_ms: u64,
    /// 点关闭键时做什么：0 = 每次询问，1 = 最小化到托盘（默认），2 = 直接退出
    pub close_action: u8,
    /// 音量均衡（ReplayGain）：按标签把响度压到同一水平，只衰减不放大
    pub replay_gain: bool,
    /// 强调色下标（0..4）：theme::ACCENTS 的下标
    pub accent: u8,
    /// 歌词显示：0 原文 / 1 双语 / 2 翻译
    pub lyrics_display: u8,
    /// 按曲目的播放进度（路径 → 毫秒），最多保留 200 条
    pub positions: Vec<TrackPos>,
    /// 主题跟随 Windows 浅色/深色
    pub theme_follow: bool,
    /// 启动时自动扫描
    pub auto_scan: bool,
    /// 递归扫描子目录
    pub scan_recursive: bool,
    /// 扫描完成/失败提示
    pub scan_notify: bool,
    /// 显示专辑封面（列表/网格/底栏/沉浸）
    pub show_covers: bool,
    /// 显示 A-Z 索引栏
    pub show_az: bool,
    /// 界面密度：0 紧凑 / 1 标准 / 2 宽松
    pub density: u8,
    /// Win11 系统圆角
    pub window_rounded: bool,
    /// 按曲目断点续播
    pub resume_position: bool,
    /// 自动播放下一首
    pub auto_next: bool,
    /// 记住播放模式
    pub remember_mode: bool,
    /// 记住音量
    pub remember_volume: bool,
    /// 切歌淡入淡出时长（毫秒），0 = 关闭
    pub fade_ms: u32,
    /// 全局快捷键
    pub hotkeys: Vec<HotkeyCfg>,
    /// 输出设备名（空 = 系统默认）
    pub output_device: String,
    /// 缓冲大小（采样点，0 = 设备默认）
    pub buffer_size: u32,
    /// 最近播放路径（最新在前，上限 100）
    pub recent: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dark: true,
            volume: 0.8,
            window: None,
            maximized: false,
            folders_open: true,
            playlists_open: true,
            play_mode: "loop".to_string(),
            folders: Vec::new(),
            playlists: Vec::new(),
            plays: Vec::new(),
            queue: Vec::new(),
            queue_pos: 0,
            queue_ms: 0,
            // 默认「最小化到托盘」：关闭 = 继续后台播放，与主流播放器一致。
            // 想知道关掉时发生什么的人可以在设置页选「每次询问」。
            close_action: 1,
            replay_gain: false,
            accent: 0,
            lyrics_display: 1,
            positions: Vec::new(),
            theme_follow: false,
            auto_scan: true,
            scan_recursive: true,
            scan_notify: true,
            show_covers: true,
            show_az: true,
            density: 1,
            window_rounded: true,
            resume_position: true,
            auto_next: true,
            remember_mode: true,
            remember_volume: true,
            fade_ms: 150,
            hotkeys: vec![
                HotkeyCfg { action: 0, binding: "Ctrl+Alt+Space".to_string() },
                HotkeyCfg { action: 1, binding: "Ctrl+Alt+Left".to_string() },
                HotkeyCfg { action: 2, binding: "Ctrl+Alt+Right".to_string() },
            ],
            output_device: String::new(),
            buffer_size: 0,
            recent: Vec::new(),
        }
    }
}

impl Config {
    pub fn dir() -> PathBuf {
        let base = std::env::var("APPDATA")
            .ok()
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("USERPROFILE").ok().map(|p| {
                    PathBuf::from(p).join("AppData").join("Roaming")
                })
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("RustPlayer")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("config.json")
    }

    pub fn load() -> Config {
        let mut c = Config::default();
        let Ok(text) = fs::read_to_string(Self::path()) else { return c };
        // a BOM would make the first byte unmatchable; editors like to add one
        let text = text.trim_start_matches('\u{feff}');
        let Some(root) = parse(text) else { return c };

        if let Some(v) = root.get("dark").and_then(J::as_bool) {
            c.dark = v;
        }
        if let Some(v) = root.get("volume").and_then(J::as_f64) {
            c.volume = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(v) = root.get("maximized").and_then(J::as_bool) {
            c.maximized = v;
        }
        if let Some(v) = root.get("folders_open").and_then(J::as_bool) {
            c.folders_open = v;
        }
        if let Some(v) = root.get("playlists_open").and_then(J::as_bool) {
            c.playlists_open = v;
        }
        if let Some(v) = root.get("replay_gain").and_then(J::as_bool) {
            c.replay_gain = v;
        }
        if let Some(v) = root.get("accent").and_then(J::as_f64) {
            c.accent = (v as u8).min(4);
        }
        if let Some(v) = root.get("close_action").and_then(J::as_f64) {
            c.close_action = (v as u8).min(2);
        }
        if let Some(v) = root.get("lyrics_display").and_then(J::as_f64) {
            c.lyrics_display = (v as u8).min(2);
        }
        let bools: [(&str, &mut bool); 10] = [
            ("theme_follow", &mut c.theme_follow),
            ("auto_scan", &mut c.auto_scan),
            ("scan_recursive", &mut c.scan_recursive),
            ("scan_notify", &mut c.scan_notify),
            ("show_covers", &mut c.show_covers),
            ("show_az", &mut c.show_az),
            ("window_rounded", &mut c.window_rounded),
            ("resume_position", &mut c.resume_position),
            ("auto_next", &mut c.auto_next),
            ("remember_mode", &mut c.remember_mode),
        ];
        let mut bools = bools;
        for (i, (key, slot)) in bools.iter_mut().enumerate() {
            let _ = i;
            if let Some(v) = root.get(key).and_then(J::as_bool) {
                **slot = v;
            }
        }
        if let Some(v) = root.get("remember_volume").and_then(J::as_bool) {
            c.remember_volume = v;
        }
        if let Some(v) = root.get("density").and_then(J::as_f64) {
            c.density = (v as u8).min(2);
        }
        if let Some(v) = root.get("fade_ms").and_then(J::as_f64) {
            c.fade_ms = (v as u32).min(2000);
        }
        if let Some(v) = root.get("buffer_size").and_then(J::as_f64) {
            c.buffer_size = (v as u32).min(8192);
        }
        if let Some(v) = root.get("output_device").and_then(J::as_str) {
            c.output_device = v.to_string();
        }
        if let Some(arr) = root.get("hotkeys").and_then(J::as_arr) {
            c.hotkeys = arr.iter().filter_map(|h| {
                let action = h.get("action").and_then(J::as_f64)? as u8;
                let binding = h.get("binding").and_then(J::as_str)?.to_string();
                Some(HotkeyCfg { action, binding })
            }).collect();
        }
        if let Some(arr) = root.get("recent").and_then(J::as_arr) {
            c.recent = arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string()))
                .take(100).collect();
        }
        if let Some(arr) = root.get("positions").and_then(J::as_arr) {
            c.positions = arr.iter().filter_map(|p| {
                let path = p.get("path").and_then(J::as_str)?.to_string();
                let ms = p.get("ms").and_then(J::as_f64).unwrap_or(0.0).max(0.0) as u64;
                Some(TrackPos { path, ms })
            }).take(200).collect();
        }
        if let Some(v) = root.get("play_mode").and_then(J::as_str) {
            c.play_mode = v.to_string();
        } else if let Some(v) = root.get("shuffle").and_then(J::as_bool) {
            // 兼容上一版：只有 bool，true 映射成随机，false 保持顺序
            if v { c.play_mode = "shuffle".to_string(); }
        }
        if let Some(w) = root.get("window") {
            let (x, y, ww, hh) = (
                w.get("x").and_then(J::as_i32),
                w.get("y").and_then(J::as_i32),
                w.get("w").and_then(J::as_i32),
                w.get("h").and_then(J::as_i32),
            );
            if let (Some(x), Some(y), Some(ww), Some(hh)) = (x, y, ww, hh) {
                if ww > 320 && hh > 240 {
                    c.window = Some(WindowBox { x, y, w: ww, h: hh });
                }
            }
        }
        if let Some(list) = root.get("folders").and_then(J::as_arr) {
            c.folders = list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        }
        if let Some(list) = root.get("queue").and_then(J::as_arr) {
            c.queue = list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        }
        if let Some(v) = root.get("queue_pos").and_then(J::as_f64) {
            c.queue_pos = v.max(0.0) as usize;
        }
        if let Some(v) = root.get("queue_ms").and_then(J::as_f64) {
            c.queue_ms = v.max(0.0) as u64;
        }
        if let Some(list) = root.get("plays").and_then(J::as_arr) {
            c.plays = list.iter().filter_map(|p| {
                let path = p.get("path").and_then(J::as_str)?.to_string();
                let count = p.get("count").and_then(J::as_f64).unwrap_or(0.0).max(0.0) as u32;
                Some(PlayStat { path, count })
            }).collect();
        }
        if let Some(list) = root.get("playlists").and_then(J::as_arr) {
            c.playlists = list.iter().enumerate().filter_map(|(idx, p)| {
                let name = p.get("name").and_then(J::as_str)?.to_string();
                let tracks = p.get("tracks").and_then(J::as_arr)
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                let tone = p.get("tone").and_then(J::as_f64)
                    .map(|v| (v as u8).min(4))
                    .unwrap_or((idx % 5) as u8);
                Some(Playlist { name, tracks, tone })
            }).collect();
        }
        c
    }

    /// 写入成功返回 true。**任何失败都保留旧文件**：以前失败后直接
    /// `fs::write(&path, ...)` 覆盖正式配置，写到一半失败就会截断歌单/队列。
    pub fn save(&self) -> bool {
        let dir = Self::dir();
        if fs::create_dir_all(&dir).is_err() {
            return false;
        }
        let body = self.to_json();
        let path = Self::path();
        let tmp = dir.join("config.json.tmp");
        // write-then-rename so a crash mid-write cannot truncate the old file
        let ok = fs::write(&tmp, body.as_bytes()).is_ok() && fs::rename(&tmp, &path).is_ok();
        if !ok {
            // 失败时清掉半成品；绝不回退到"直接覆盖正式文件"
            let _ = fs::remove_file(&tmp);
        }
        ok
    }

    fn to_json(&self) -> String {
        let mut s = String::with_capacity(256);
        s.push_str("{\n  \"version\": 1,\n");
        s.push_str(&format!("  \"dark\": {},\n", self.dark));
        s.push_str(&format!("  \"volume\": {:.3},\n", self.volume));
        match &self.window {
            Some(w) => s.push_str(&format!(
                "  \"window\": {{ \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {} }},\n",
                w.x, w.y, w.w, w.h
            )),
            None => s.push_str("  \"window\": null,\n"),
        }
        s.push_str(&format!("  \"maximized\": {},\n", self.maximized));
        s.push_str(&format!("  \"folders_open\": {},\n", self.folders_open));
        s.push_str(&format!("  \"playlists_open\": {},\n", self.playlists_open));
        s.push_str(&format!("  \"play_mode\": \"{}\",\n", escape(&self.play_mode)));
        s.push_str(&format!("  \"replay_gain\": {},\n", self.replay_gain));
        s.push_str(&format!("  \"accent\": {},\n", self.accent));
        s.push_str(&format!("  \"close_action\": {},\n", self.close_action));
        s.push_str("  \"folders\": [");
        for (i, p) in self.folders.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push('"');
            s.push_str(&escape(p));
            s.push('"');
        }
        s.push_str("],\n");
        s.push_str("  \"playlists\": [");
        for (i, pl) in self.playlists.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str("{\"name\": \"");
            s.push_str(&escape(&pl.name));
            s.push_str("\", \"tone\": ");
            s.push_str(&pl.tone.to_string());
            s.push_str(", \"tracks\": [");
            for (j, p) in pl.tracks.iter().enumerate() {
                if j > 0 {
                    s.push_str(", ");
                }
                s.push('"');
                s.push_str(&escape(p));
                s.push('"');
            }
            s.push_str("]}");
        }
        s.push_str("],\n");
        s.push_str("  \"plays\": [");
        for (i, st) in self.plays.iter().enumerate() {
            if i > 0 { s.push_str(", "); }
            s.push_str("{\"path\": \"");
            s.push_str(&escape(&st.path));
            s.push_str("\", \"count\": ");
            s.push_str(&st.count.to_string());
            s.push('}');
        }
        s.push_str("],\n");
        s.push_str("  \"queue\": [");
        for (i, p) in self.queue.iter().enumerate() {
            if i > 0 { s.push_str(", "); }
            s.push('"');
            s.push_str(&escape(p));
            s.push('"');
        }
        s.push_str("],\n");
        s.push_str(&format!("  \"queue_pos\": {},\n", self.queue_pos));
        s.push_str(&format!("  \"queue_ms\": {},\n", self.queue_ms));
        s.push_str(&format!("  \"lyrics_display\": {},\n", self.lyrics_display));
        s.push_str(&format!("  \"theme_follow\": {},\n", self.theme_follow));
        s.push_str(&format!("  \"auto_scan\": {},\n", self.auto_scan));
        s.push_str(&format!("  \"scan_recursive\": {},\n", self.scan_recursive));
        s.push_str(&format!("  \"scan_notify\": {},\n", self.scan_notify));
        s.push_str(&format!("  \"show_covers\": {},\n", self.show_covers));
        s.push_str(&format!("  \"show_az\": {},\n", self.show_az));
        s.push_str(&format!("  \"density\": {},\n", self.density));
        s.push_str(&format!("  \"window_rounded\": {},\n", self.window_rounded));
        s.push_str(&format!("  \"resume_position\": {},\n", self.resume_position));
        s.push_str(&format!("  \"auto_next\": {},\n", self.auto_next));
        s.push_str(&format!("  \"remember_mode\": {},\n", self.remember_mode));
        s.push_str(&format!("  \"remember_volume\": {},\n", self.remember_volume));
        s.push_str(&format!("  \"fade_ms\": {},\n", self.fade_ms));
        s.push_str(&format!("  \"output_device\": \"{}\",\n", escape(&self.output_device)));
        s.push_str(&format!("  \"buffer_size\": {},\n", self.buffer_size));
        s.push_str("  \"hotkeys\": [");
        for (i, h) in self.hotkeys.iter().enumerate() {
            if i > 0 { s.push_str(", "); }
            s.push_str(&format!("{{\"action\": {}, \"binding\": \"{}\"}}", h.action, escape(&h.binding)));
        }
        s.push_str("],\n");
        s.push_str("  \"recent\": [");
        for (i, p) in self.recent.iter().enumerate() {
            if i > 0 { s.push_str(", "); }
            s.push('"'); s.push_str(&escape(p)); s.push('"');
        }
        s.push_str("],\n");
        s.push_str("  \"positions\": [");
        for (i, p) in self.positions.iter().enumerate() {
            if i > 0 { s.push_str(", "); }
            s.push_str("{\"path\": \"");
            s.push_str(&escape(&p.path));
            s.push_str("\", \"ms\": ");
            s.push_str(&p.ms.to_string());
            s.push('}');
        }
        s.push_str("]\n}\n");
        s
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Minimal JSON
// ---------------------------------------------------------------------------
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            J::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            J::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_i32(&self) -> Option<i32> {
        self.as_f64().map(|n| n.round() as i32)
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[J]> {
        match self {
            J::Arr(v) => Some(v.as_slice()),
            _ => None,
        }
    }
}

fn parse(text: &str) -> Option<J> {
    let mut p = P { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    Some(v)
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while let Some(c) = self.byte() {
            if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn byte(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn value(&mut self) -> Option<J> {
        self.ws();
        match self.byte()? {
            b'{' => self.obj(),
            b'[' => self.arr(),
            b'"' => self.string().map(J::Str),
            b't' => self.lit("true", J::Bool(true)),
            b'f' => self.lit("false", J::Bool(false)),
            b'n' => self.lit("null", J::Null),
            _ => self.num(),
        }
    }

    fn lit(&mut self, word: &str, v: J) -> Option<J> {
        let w = word.as_bytes();
        if self.b.len() >= self.i + w.len() && &self.b[self.i..self.i + w.len()] == w {
            self.i += w.len();
            Some(v)
        } else {
            None
        }
    }

    fn num(&mut self) -> Option<J> {
        let start = self.i;
        while matches!(self.byte(), Some(b'-') | Some(b'+') | Some(b'.') | Some(b'e')
            | Some(b'E') | Some(b'0'..=b'9')) {
            self.i += 1;
        }
        if start == self.i {
            return None;
        }
        std::str::from_utf8(&self.b[start..self.i]).ok()?.parse::<f64>().ok().map(J::Num)
    }

    fn string(&mut self) -> Option<String> {
        if self.byte() != Some(b'"') {
            return None;
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.byte()?;
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = self.byte()?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // surrogate pair: \uD83D\uDE00 style
                                if self.byte() == Some(b'\\') && self.b.get(self.i + 1) == Some(&b'u') {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    let code = 0x10000u32
                                        + (((hi as u32) - 0xD800) << 10)
                                        + ((lo as u32).saturating_sub(0xDC00));
                                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                                } else {
                                    out.push('\u{fffd}');
                                }
                            } else {
                                out.push(char::from_u32(hi as u32).unwrap_or('\u{fffd}'));
                            }
                        }
                        _ => return None,
                    }
                }
                _ => {
                    let len = utf8_len(c);
                    let start = self.i - 1;
                    if len == 0 || start + len > self.b.len() {
                        return None;
                    }
                    self.i = start + len;
                    out.push_str(std::str::from_utf8(&self.b[start..start + len]).ok()?);
                }
            }
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let slice = self.b.get(self.i..self.i + 4)?;
        let s = std::str::from_utf8(slice).ok()?;
        let v = u16::from_str_radix(s, 16).ok()?;
        self.i += 4;
        Some(v)
    }

    fn arr(&mut self) -> Option<J> {
        self.i += 1;
        let mut v = Vec::new();
        loop {
            self.ws();
            match self.byte() {
                Some(b']') => {
                    self.i += 1;
                    return Some(J::Arr(v));
                }
                Some(_) => {
                    v.push(self.value()?);
                    self.ws();
                    match self.byte() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Some(J::Arr(v));
                        }
                        _ => return None,
                    }
                }
                None => return None,
            }
        }
    }

    fn obj(&mut self) -> Option<J> {
        self.i += 1;
        let mut kv = Vec::new();
        loop {
            self.ws();
            match self.byte() {
                Some(b'}') => {
                    self.i += 1;
                    return Some(J::Obj(kv));
                }
                Some(b'"') => {
                    let k = self.string()?;
                    self.ws();
                    if self.byte() != Some(b':') {
                        return None;
                    }
                    self.i += 1;
                    let v = self.value()?;
                    kv.push((k, v));
                    self.ws();
                    match self.byte() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Some(J::Obj(kv));
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b1_1110 {
        4
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field<'a>(root: &'a J, key: &str) -> Option<&'a J> {
        root.get(key)
    }

    #[test]
    fn extended_fields_are_written_to_json() {
        let mut c = Config { lyrics_display: 2, ..Config::default() };
        c.playlists.push(Playlist {
            name: "深夜".to_string(),
            tracks: vec!["C:/a.flac".to_string()],
            tone: 3,
        });
        c.positions.push(TrackPos { path: "C:/a.flac".to_string(), ms: 42_000 });
        let root = parse(&c.to_json()).expect("json parses");
        assert_eq!(field(&root, "lyrics_display").and_then(J::as_f64), Some(2.0));
        let pos = field(&root, "positions").and_then(J::as_arr).and_then(|a| a.first());
        assert_eq!(pos.and_then(|p| p.get("ms")).and_then(J::as_f64), Some(42_000.0));
        let pl = field(&root, "playlists").and_then(J::as_arr).and_then(|a| a.first());
        assert_eq!(pl.and_then(|p| p.get("tone")).and_then(J::as_f64), Some(3.0));
    }
}
