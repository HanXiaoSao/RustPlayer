//! 扫描指纹缓存：`路径 + (文件大小, 修改时间)` → 已解析的元数据。
//!
//! 启动时每首都要读 FLAC/ID3 头解析标题歌手专辑，万首库要几百毫秒到几秒。
//! 这里把上次解析结果落盘，命中指纹就**直接构造 Track，不再打开音频文件**；
//! 文件被改动（大小或 mtime 变化）自然失配，自动重新解析。
//!
//! 内存：表只在扫描期间驻留，`add_paths` 结束即释放，稳态占用为 0。
//! 磁盘：二进制紧凑格式，每条 ≈ 路径长度 + 130 字节，千首库约 200KB。
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use crate::flac::Track;

// 版本号：字段布局变化就改这里，旧缓存自动作废（宁可慢一次，不要错位）
const MAGIC: [u8; 4] = *b"SCN6";
/// 条目上限：防止异常曲库把缓存文件写爆（6 万首 ≈ 12MB 磁盘）
const MAX_ENTRIES: usize = 60_000;
/// 单个字符串字段的上限（路径 / 标签不会有 4KB）
const MAX_STR: usize = 4096;

pub(crate) struct Entry {
    pub(crate) size: u64,
    pub(crate) mtime: u64,
    pub(crate) duration: u32,
    pub(crate) cover_offset: u64,
    pub(crate) cover_len: u32,
    /// ReplayGain 曲目增益（dB）
    pub(crate) gain: f32,
    pub(crate) rate: u32,
    pub(crate) bits: u8,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) py: String,
}

fn path() -> PathBuf {
    crate::config::Config::dir().join("scan.bin")
}

/// 文件指纹：大小 + 修改时间（秒）。取不到就说"没有指纹"，调用方退回真解析。
pub(crate) fn fingerprint(p: &str) -> Option<(u64, u64)> {
    let md = fs::metadata(p).ok()?;
    let mt = md.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((md.len(), mt))
}

impl Entry {
    pub(crate) fn from_track(t: &Track, size: u64, mtime: u64) -> Entry {
        Entry {
            size, mtime,
            duration: t.duration,
            cover_offset: t.cover_offset,
            cover_len: t.cover_len,
            gain: t.gain,
            rate: t.rate,
            bits: t.bits,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            py: t.py.clone(),
        }
    }

    /// 直接把缓存还原成 Track；`album_idx` 由 `rebuild_albums` 稍后填。
    pub(crate) fn to_track(&self, path: &str) -> Track {
        Track {
            path: path.to_string(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            duration: self.duration,
            cover_offset: self.cover_offset,
            cover_len: self.cover_len,
            gain: self.gain,
            rate: self.rate,
            bits: self.bits,
            album_idx: 0,
            py: self.py.clone(),
            size: self.size,
        }
    }
}

fn write_str<W: Write>(w: &mut W, s: &str) -> std::io::Result<()> {
    let b = s.as_bytes();
    w.write_all(&(b.len() as u32).to_le_bytes())?;
    w.write_all(b)
}

fn read_str<R: Read>(r: &mut R) -> Option<String> {
    let mut lb = [0u8; 4];
    r.read_exact(&mut lb).ok()?;
    let n = u32::from_le_bytes(lb) as usize;
    if n > MAX_STR { return None; }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

/// 读缓存。任何损坏（截断、魔数不符）都只丢弃剩余部分，不影响启动。
pub(crate) fn load() -> HashMap<String, Entry> {
    let mut map = HashMap::new();
    let Ok(f) = File::open(path()) else { return map };
    let mut r = BufReader::new(f);
    let mut magic = [0u8; 4];
    if r.read_exact(&mut magic).is_err() || magic != MAGIC { return map; }
    while let Some(p) = read_str(&mut r) {
        let mut buf = [0u8; 41];
        if r.read_exact(&mut buf).is_err() { break; }
        let size = u64::from_le_bytes(buf[0..8].try_into().unwrap());
        let mtime = u64::from_le_bytes(buf[8..16].try_into().unwrap());
        let duration = u32::from_le_bytes(buf[16..20].try_into().unwrap());
        let cover_offset = u64::from_le_bytes(buf[20..28].try_into().unwrap());
        let cover_len = u32::from_le_bytes(buf[28..32].try_into().unwrap());
        let gain = f32::from_le_bytes(buf[32..36].try_into().unwrap());
        let rate = u32::from_le_bytes(buf[36..40].try_into().unwrap());
        let bits = buf[40];
        let Some(title) = read_str(&mut r) else { break };
        let Some(artist) = read_str(&mut r) else { break };
        let Some(album) = read_str(&mut r) else { break };
        let Some(py) = read_str(&mut r) else { break };
        map.insert(p, Entry { size, mtime, duration, cover_offset, cover_len, gain, rate, bits,
                              title, artist, album, py });
        if map.len() >= MAX_ENTRIES { break; }
    }
    map
}

/// 写缓存：只保留 `keep` 里仍存在的路径（曲库删掉的歌不会永远占着缓存）。
/// write-then-rename，中途崩溃不会留下半个文件。
pub(crate) fn save(map: &HashMap<String, Entry>, keep: &HashSet<String>) {
    let dir = crate::config::Config::dir();
    if fs::create_dir_all(&dir).is_err() { return; }
    let final_path = path();
    let tmp = dir.join("scan.bin.tmp");
    let Ok(f) = File::create(&tmp) else { return };
    let mut w = BufWriter::new(f);
    let mut ok = w.write_all(&MAGIC).is_ok();
    if ok {
        let mut n = 0usize;
        for (p, e) in map {
            if !keep.contains(p) { continue; }
            ok = write_str(&mut w, p).is_ok()
                && w.write_all(&e.size.to_le_bytes()).is_ok()
                && w.write_all(&e.mtime.to_le_bytes()).is_ok()
                && w.write_all(&e.duration.to_le_bytes()).is_ok()
                && w.write_all(&e.cover_offset.to_le_bytes()).is_ok()
                && w.write_all(&e.cover_len.to_le_bytes()).is_ok()
                && w.write_all(&e.gain.to_le_bytes()).is_ok()
                && w.write_all(&e.rate.to_le_bytes()).is_ok()
                && w.write_all(&[e.bits]).is_ok()
                && write_str(&mut w, &e.title).is_ok()
                && write_str(&mut w, &e.artist).is_ok()
                && write_str(&mut w, &e.album).is_ok()
                && write_str(&mut w, &e.py).is_ok();
            if !ok { break; }
            n += 1;
            if n >= MAX_ENTRIES { break; }
        }
    }
    if ok && w.flush().is_ok() {
        drop(w);
        let _ = fs::rename(&tmp, &final_path);
    } else {
        drop(w);
        let _ = fs::remove_file(&tmp);
    }
}
