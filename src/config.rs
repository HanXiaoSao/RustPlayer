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

/// 用户自建歌单：名字可以重名（界面里用下标区分），曲目存绝对路径，
/// 和 `liked` 一样能扛住重扫后的下标变化。
#[derive(Clone, Debug)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<String>,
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
    /// "list" or "grid": the library opens the way it was left
    pub view_mode: String,
    /// 播放模式："loop"（默认）/ "single" / "shuffle"；旧值 "sequential" 读入时归为 loop
    pub play_mode: String,
    /// music folders scanned on every start; the library lives here, not in a DB
    pub folders: Vec<String>,
    /// absolute track paths; a path is a stable id even after re-scanning
    pub liked: Vec<String>,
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
    /// 点关闭键时做什么：0 = 每次询问，1 = 最小化到托盘，2 = 直接退出
    pub close_action: u8,
    /// 音量均衡（ReplayGain）：按标签把响度压到同一水平，只衰减不放大
    pub replay_gain: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dark: true,
            volume: 0.8,
            window: None,
            maximized: false,
            folders_open: true,
            view_mode: "list".to_string(),
            play_mode: "loop".to_string(),
            folders: Vec::new(),
            liked: Vec::new(),
            playlists: Vec::new(),
            plays: Vec::new(),
            queue: Vec::new(),
            queue_pos: 0,
            queue_ms: 0,
            close_action: 0,
            replay_gain: false,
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
        if let Some(v) = root.get("view_mode").and_then(J::as_str) {
            c.view_mode = if v.eq_ignore_ascii_case("grid") {
                "grid".to_string()
            } else {
                "list".to_string()
            };
        }
        if let Some(v) = root.get("replay_gain").and_then(J::as_bool) {
            c.replay_gain = v;
        }
        if let Some(v) = root.get("close_action").and_then(J::as_f64) {
            c.close_action = (v as u8).min(2);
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
        if let Some(list) = root.get("liked").and_then(J::as_arr) {
            c.liked = list.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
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
            c.playlists = list.iter().filter_map(|p| {
                let name = p.get("name").and_then(J::as_str)?.to_string();
                let tracks = p.get("tracks").and_then(J::as_arr)
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                Some(Playlist { name, tracks })
            }).collect();
        }
        c
    }

    pub fn save(&self) {
        let dir = Self::dir();
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        let body = self.to_json();
        let path = Self::path();
        let tmp = dir.join("config.json.tmp");
        // write-then-rename so a crash mid-write cannot truncate the old file
        if fs::write(&tmp, body.as_bytes()).is_ok() && fs::rename(&tmp, &path).is_ok() {
            return;
        }
        let _ = fs::write(&path, body.as_bytes());
        let _ = fs::remove_file(&tmp);
    }

    fn to_json(&self) -> String {
        let mut s = String::with_capacity(256 + self.liked.len() * 48);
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
        s.push_str(&format!("  \"view_mode\": \"{}\",\n", escape(&self.view_mode)));
        s.push_str(&format!("  \"play_mode\": \"{}\",\n", escape(&self.play_mode)));
        s.push_str(&format!("  \"replay_gain\": {},\n", self.replay_gain));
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
        s.push_str("  \"liked\": [");
        for (i, p) in self.liked.iter().enumerate() {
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
            s.push_str("\", \"tracks\": [");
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
        s.push_str(&format!("  \"queue_ms\": {}\n}}\n", self.queue_ms));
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
    } else if b >> 3 == 0b1111_0 {
        4
    } else {
        0
    }
}
