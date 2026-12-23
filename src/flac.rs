//! 音频文件元数据（无 UI / 无 GDI，只依赖 std + symphonia）。
//!
//! FLAC 走下面的手写解析（STREAMINFO / VORBIS_COMMENT / PICTURE，一次读几十字节）；
//! 其它主流格式（mp3 / m4a(AAC,ALAC) / wav / ogg）交给 symphonia 的探测 + 元数据，
//! 封面由 ID3v2 APIC / MP4 `covr` 两个小解析器补上。
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 扫描器认的扩展名。解码能力由 Cargo.toml 里 symphonia 的 feature 决定：
/// flac / alac / mp3 / aac / isomp4 / wav / pcm / ogg / vorbis。
/// （ape / wma / opus 暂不支持：symphonia 没有对应解码器，列出来只会变成扫描不到。）
pub(crate) fn is_supported(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "flac" | "mp3" | "m4a" | "mp4" | "aac" | "wav" | "ogg" | "oga")
}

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
    /// ReplayGain 曲目增益（dB）；0.0 = 没有标签或解析失败
    pub(crate) gain: f32,
    /// 采样率（Hz）；0 = 未知
    pub(crate) rate: u32,
    /// 位深（bit）；0 = 未知
    pub(crate) bits: u8,
    /// 标题/歌手/专辑的全拼+连写+首字母搜索串（扫描期生成，查询期只用包含比较）
    pub(crate) py: String,
    /// 文件字节数（设置页文件夹统计用）
    pub(crate) size: u64,
}

fn py_of(title: &str, artist: &str, album: &str) -> String {
    crate::pinyin_search::combined(title, artist, album)
}

/// `"+2.35 dB"` / `"-1.20 dB"` / `"2.35"` → f32；解析不出来就当没有标签（0 dB）。
fn parse_gain_db(s: &str) -> f32 {
    let first = s.split_whitespace().next().unwrap_or("");
    first.parse::<f32>().unwrap_or(0.0)
}

pub(crate) fn scan_flac(path: &str) -> Option<Track> {
    let mut f = File::open(path).ok()?;
    let file_size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() { return None; }
    // 有的压制工具会在 FLAC 前面贴一个 ID3v2 头（foobar2000 旧版、部分脚本）。
    // 以前只认第一段 "fLaC"，这类文件整首被当成非 FLAC 丢掉。ID3v2 的 size 是
    // 4 字节 syncsafe（每字节只用低 7 位），footer 标志 0x10 时还要再跳 10 字节。
    if sig[0] == b'I' && sig[1] == b'D' && sig[2] == b'3' {
        let mut rest = [0u8; 6];
        if f.read_exact(&mut rest).is_err() { return None; }
        let flags = rest[1];
        let size = ((rest[2] as u64 & 0x7f) << 21)
            | ((rest[3] as u64 & 0x7f) << 14)
            | ((rest[4] as u64 & 0x7f) << 7)
            | (rest[5] as u64 & 0x7f);
        let skip = 10 + size + if flags & 0x10 != 0 { 10 } else { 0 };
        if f.seek(SeekFrom::Start(skip)).is_err() { return None; }
        if f.read_exact(&mut sig).is_err() { return None; }
    }
    if &sig != b"fLaC" { return None; }

    let (mut title, mut artist, mut album) = (String::new(), String::new(), String::new());
    let mut gain = 0.0f32;
    let mut bits = 0u8;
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
                // 这 8 字节里还压着 3bit 声道 + 5bit 位深，位深用于音质标签
                bits = (((v >> 36) & 0x1F) + 1) as u8;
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
                            // ReplayGain：Vorbis Comment 里的 "+2.35 dB" 文本
                            if gain == 0.0 {
                                if let Some(v) = s.strip_prefix("REPLAYGAIN_TRACK_GAIN=") {
                                    gain = parse_gain_db(v);
                                }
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
    let title = if title.is_empty() { name } else { title };
    let py = py_of(&title, &artist, &album);
    Some(Track {
        path: path.to_string(),
        title,
        artist,
        album,
        album_idx: 0,
        duration: if rate > 0 { (total / rate as u64) as u32 } else { 0 },
        cover_offset,
        cover_len,
        gain,
        rate,
        bits,
        py,
        size: file_size,
    })
}

// ---------------------------------------------------------------------------
// Non-FLAC formats: symphonia probe for tags/duration, small parsers for art
// ---------------------------------------------------------------------------

/// 统一入口：按扩展名挑解析器，任何格式都返回同一种 `Track`。
pub(crate) fn scan_track(path: &str) -> Option<Track> {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "flac" {
        if let Some(t) = scan_flac(path) {
            return Some(t);
        }
    }
    scan_other(path)
}

fn scan_other(path: &str) -> Option<Track> {
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::{MetadataOptions, StandardTagKey};
    use symphonia::core::probe::Hint;

    let file = File::open(path).ok()?;
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    let mut format = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?
        .format;

    let (mut title, mut artist, mut album) = (String::new(), String::new(), String::new());
    let mut gain = 0.0f32;
    if let Some(rev) = format.metadata().current() {
        for tag in rev.tags() {
            let v = tag.value.to_string();
            if let Some(key) = tag.std_key {
                match key {
                    StandardTagKey::TrackTitle if title.is_empty() => title = v.clone(),
                    StandardTagKey::Artist if artist.is_empty() => artist = v.clone(),
                    StandardTagKey::Album if album.is_empty() => album = v.clone(),
                    _ => {}
                }
            }
            // ReplayGain 不是标准 key（MP3 的 TXXX / MP4 的自定义原子都会落到原始键名）
            if gain == 0.0 && tag.key.eq_ignore_ascii_case("REPLAYGAIN_TRACK_GAIN") {
                gain = parse_gain_db(&v);
            }
        }
    }

    let mut total_secs = 0u32;
    let mut rate = 0u32;
    let mut bits = 0u8;
    if let Some(t) = format.default_track() {
        rate = t.codec_params.sample_rate.unwrap_or(0);
        bits = t.codec_params.bits_per_sample.unwrap_or(0).min(64) as u8;
        if let (Some(n), Some(r)) = (t.codec_params.n_frames, t.codec_params.sample_rate) {
            if r > 0 {
                total_secs = (n / r as u64).min(u32::MAX as u64) as u32;
            }
        }
    }
    // mp3 多数没有总样本数（无 Xing 头），用首帧码率估一个，进度条才有总长
    if total_secs == 0 {
        total_secs = mp3_duration_secs(path).unwrap_or(0);
    }

    let (cover_offset, cover_len) = id3_picture(path)
        .or_else(|| mp4_cover(path))
        .unwrap_or((0, 0));

    let name = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("?")
        .to_string();
    let title = if title.is_empty() { name } else { title };
    let py = py_of(&title, &artist, &album);
    Some(Track {
        path: path.to_string(),
        title,
        artist,
        album,
        album_idx: 0,
        duration: total_secs,
        cover_offset,
        cover_len,
        gain,
        rate,
        bits,
        py,
        size: file_size,
    })
}

fn syncsafe(b: &[u8]) -> u32 {
    ((b[0] as u32 & 0x7f) << 21)
        | ((b[1] as u32 & 0x7f) << 14)
        | ((b[2] as u32 & 0x7f) << 7)
        | (b[3] as u32 & 0x7f)
}

/// ID3v2 里的第一张 APIC 图：返回 (图片数据在文件里的偏移, 长度)。
/// 解析只读前 512 字节的帧头（mime / 图片类型 / 描述都在前面）。
fn id3_picture(path: &str) -> Option<(u64, u32)> {
    let mut f = File::open(path).ok()?;
    let mut h = [0u8; 10];
    if f.read_exact(&mut h).is_err() {
        return None;
    }
    if &h[0..3] != b"ID3" {
        return None;
    }
    let ver = h[3];
    if ver < 3 {
        return None; // v2.2 的帧头布局不同，不值得为它加分支
    }
    let flags = h[5];
    let tag_end = 10 + syncsafe(&h[6..10]) as u64;
    let mut pos = 10u64;
    // 扩展头（0x40）：v2.4 长度是 syncsafe，v2.3 是普通大端 4 字节（含自身）
    if flags & 0x40 != 0 && pos + 4 <= tag_end {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut eh = [0u8; 4];
        f.read_exact(&mut eh).ok()?;
        let ext = if ver == 4 {
            syncsafe(&eh) as u64
        } else {
            u32::from_be_bytes(eh) as u64
        };
        pos += ext.max(4);
    }

    while pos + 10 <= tag_end {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut fh = [0u8; 10];
        f.read_exact(&mut fh).ok()?;
        if fh[0] == 0 {
            break; // 进入 padding 区
        }
        let fsize = if ver == 4 {
            syncsafe(&fh[4..8]) as u64
        } else {
            u32::from_be_bytes([fh[4], fh[5], fh[6], fh[7]]) as u64
        };
        if &fh[0..4] == b"APIC" && fsize > 0 {
            let body = pos + 10;
            let mut buf = vec![0u8; fsize.min(512) as usize];
            f.seek(SeekFrom::Start(body)).ok()?;
            f.read_exact(&mut buf).ok()?;
            if let Some(off) = apic_data_offset(&buf) {
                if (off as u64) < fsize {
                    return Some((body + off as u64, (fsize - off as u64) as u32));
                }
            }
        }
        pos += 10 + fsize;
    }
    None
}

/// APIC 帧体：<编码 1><mime 0><图片类型 1><描述 0>[图片数据]
fn apic_data_offset(b: &[u8]) -> Option<usize> {
    if b.is_empty() {
        return None;
    }
    let enc = b[0];
    let mut p = 1;
    while p < b.len() && b[p] != 0 {
        p += 1;
    }
    p += 1; // mime 的 0
    p += 1; // 图片类型
    if enc == 1 || enc == 2 {
        while p + 1 < b.len() && !(b[p] == 0 && b[p + 1] == 0) {
            p += 2;
        }
        p += 2;
    } else {
        while p < b.len() && b[p] != 0 {
            p += 1;
        }
        p += 1;
    }
    if p < b.len() { Some(p) } else { None }
}

/// MP4/M4A：moov > udta > meta > ilst > covr > data。
/// 只认标准嵌套，读到的 data 内容前 8 字节是 version/flags + locale。
fn mp4_cover(path: &str) -> Option<(u64, u32)> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let ilst = find_atom(&mut f, 0, len, b"ilst", 0)?;
    let covr = find_atom(&mut f, ilst.0, ilst.1, b"covr", 0)?;
    let data = find_atom(&mut f, covr.0, covr.1, b"data", 0)?;
    let start = data.0 + 8;
    if data.1 <= start {
        return None;
    }
    Some((start, (data.1 - start).min(u32::MAX as u64) as u32))
}

fn find_atom(f: &mut File, start: u64, end: u64, want: &[u8; 4], depth: u32) -> Option<(u64, u64)> {
    if depth > 6 {
        return None;
    }
    let mut pos = start;
    while pos + 8 <= end {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h).ok()?;
        let mut size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let typ = [h[4], h[5], h[6], h[7]];
        let mut hdr = 8u64;
        if size == 1 {
            let mut l = [0u8; 8];
            f.read_exact(&mut l).ok()?;
            size = u64::from_be_bytes(l);
            hdr = 16;
        } else if size == 0 {
            size = end - pos;
        }
        if size < hdr || pos + size > end {
            return None;
        }
        let body = pos + hdr;
        let body_end = pos + size;
        if &typ == want {
            return Some((body, body_end));
        }
        if typ == *b"moov" || typ == *b"udta" || typ == *b"ilst"
            || typ == *b"trak" || typ == *b"mdia" || typ == *b"minf" || typ == *b"stbl" {
            if let Some(r) = find_atom(f, body, body_end, want, depth + 1) {
                return Some(r);
            }
        } else if typ == *b"meta" {
            // meta 是 full box：先跳过 4 字节 version/flags
            if let Some(r) = find_atom(f, body + 4, body_end, want, depth + 1) {
                return Some(r);
            }
        }
        pos = body_end;
    }
    None
}

/// mp3 没有 Xing/Info 头时，用首帧码率 + 文件长度估时长（CBR 足够准）。
fn mp3_duration_secs(path: &str) -> Option<u32> {
    let mut f = File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    let mut offset = 0u64;
    let mut h = [0u8; 10];
    if f.read_exact(&mut h).is_ok() && &h[0..3] == b"ID3" {
        offset = 10 + syncsafe(&h[6..10]) as u64 + if h[5] & 0x10 != 0 { 10 } else { 0 };
    }
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    let mut p = 0usize;
    while p + 4 <= n {
        if buf[p] == 0xFF && (buf[p + 1] & 0xE0) == 0xE0 {
            let ver = (buf[p + 1] >> 3) & 0x03; // 3 = MPEG1, 2/0 = MPEG2/2.5
            let layer = (buf[p + 1] >> 1) & 0x03; // 1 = Layer III
            let br_idx = (buf[p + 2] >> 4) as usize;
            let sr_idx = ((buf[p + 2] >> 2) & 0x03) as usize;
            const BR1: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
            const BR2: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
            let br = if ver == 3 { BR1[br_idx] } else { BR2[br_idx] };
            if layer == 1 && br > 0 && sr_idx != 3 {
                let audio = file_len.saturating_sub(offset);
                return Some(((audio * 8) / (br as u64 * 1000)).min(u32::MAX as u64) as u32);
            }
        }
        p += 1;
    }
    None
}
