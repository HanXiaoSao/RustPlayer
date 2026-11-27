//! FLAC 元数据解析（纯 std，无 UI / 无 GDI，可跨平台复用）。
#![allow(unused_imports)]

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;



// ---------------------------------------------------------------------------
// FLAC metadata: STREAMINFO + VORBIS_COMMENT + PICTURE location (no audio read)
// ---------------------------------------------------------------------------
#[derive(Clone)]
pub(crate) struct Track {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) duration: u32,
    pub(crate) cover_offset: u64,
    pub(crate) cover_len: u32,
    /// index into State::albums, filled in by rebuild_albums()
    pub(crate) album_idx: usize,
}


pub(crate) fn scan_flac(path: &str) -> Option<Track> {
    let mut f = File::open(path).ok()?;
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() || &sig != b"fLaC" { return None; }

    let (mut title, mut artist, mut album) = (String::new(), String::new(), String::new());
    let (mut rate, mut total) = (44100u32, 0u64);
    let (mut cover_offset, mut cover_len) = (0u64, 0u32);

    loop {
        let mut hdr = [0u8; 4];
        if f.read_exact(&mut hdr).is_err() { break; }
        let last = hdr[0] & 0x80 != 0;
        let typ = hdr[0] & 0x7f;
        let len = ((hdr[1] as usize) << 16) | ((hdr[2] as usize) << 8) | hdr[3] as usize;
        let block_start = f.stream_position().ok()?;

        match typ {
            0 => {
                let mut s = [0u8; 34];
                if f.read_exact(&mut s).is_err() { return None; }
                let v = u64::from_be_bytes([s[10], s[11], s[12], s[13], s[14], s[15], s[16], s[17]]);
                rate = (v >> 44) as u32;
                total = v & ((1u64 << 36) - 1);
                f.seek(SeekFrom::Start(block_start + len as u64)).ok()?;
            }
            4 => {
                let mut b = vec![0u8; len];
                if f.read_exact(&mut b).is_err() { return None; }
                if b.len() >= 8 {
                    let vendor = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                    let mut p = 4 + vendor;
                    if p + 4 <= b.len() {
                        let count = u32::from_le_bytes([b[p], b[p+1], b[p+2], b[p+3]]) as usize;
                        p += 4;
                        for _ in 0..count {
                            if p + 4 > b.len() { break; }
                            let n = u32::from_le_bytes([b[p], b[p+1], b[p+2], b[p+3]]) as usize;
                            p += 4;
                            if p + n > b.len() { break; }
                            let s = String::from_utf8_lossy(&b[p..p+n]);
                            if title.is_empty() {
                                if let Some(v) = s.strip_prefix("TITLE=") { title = v.to_string(); }
                            }
                            if artist.is_empty() {
                                if let Some(v) = s.strip_prefix("ARTIST=") { artist = v.to_string(); }
                            }
                            if album.is_empty() {
                                if let Some(v) = s.strip_prefix("ALBUM=") { album = v.to_string(); }
                            }
                            p += n;
                        }
                    }
                }
            }
            6 => {
                // PICTURE: type(4) mime_len(4) mime desc_len(4) desc
                //          width(4) height(4) depth(4) colors(4) data_len(4) data
                // The description is usually empty, but when it is not, every
                // offset after it shifts - that used to truncate the image data.
                let mut head = [0u8; 1024];
                let n = head.len().min(len);
                if f.read_exact(&mut head[..n]).is_err() { return None; }
                let mime_len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let mut p = 8 + mime_len;
                if p + 4 <= n {
                    let desc_len =
                        u32::from_be_bytes([head[p], head[p+1], head[p+2], head[p+3]]) as usize;
                    p += 4 + desc_len;
                }
                p += 16; // width, height, depth, colors
                if p + 4 <= n {
                    let img_len = u32::from_be_bytes([head[p], head[p+1], head[p+2], head[p+3]]) as u64;
                    if img_len > 0 && p as u64 + 4 + img_len <= len as u64 {
                        cover_offset = block_start + p as u64 + 4;
                        cover_len = img_len as u32;
                    }
                }
                f.seek(SeekFrom::Start(block_start + len as u64)).ok()?;
            }
            _ => { f.seek(SeekFrom::Current(len as i64)).ok()?; }
        }
        if last { break; }
    }

    let name = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
    Some(Track {
        path: path.to_string(),
        title: if title.is_empty() { name } else { title },
        artist,
        album,
        album_idx: 0,
        duration: if rate > 0 { (total / rate as u64) as u32 } else { 0 },
        cover_offset,
        cover_len,
    })
}
