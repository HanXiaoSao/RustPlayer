//! LRC 歌词解析（逐行，纯 std + 动态 Win32 GB18030 解码）。
//!
//! 支持：
//! - 同名 `.lrc`（大小写不敏感），UTF-8 优先、失败回退 GB18030（GBK/GB2312 超集）；
//! - `[mm:ss]` / `[mm:ss.x]` / `[mm:ss.xx]` / `[mm:ss.xxx]` / `[mm:ss:xx]`；
//! - 一行多个时间标签、`[offset:±毫秒]`；
//! - 增强型逐字标签 `<mm:ss.xx>词`：只取文本（本项目仅逐行显示，不保存词级时间轴，省内存）；
//! - 翻译：同时间戳第二行、内联 `原文 / 翻译`、`原文／翻译`、英文后紧接中文。
//!
//! 每行只保存 `(时间, 原文, 可选翻译)`；没有词数组，长歌词占用远小于逐字模型。
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 一行歌词。`sub` 是翻译（双语 / 翻译模式用），没有则为 `None`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LyricLine {
    pub(crate) t: u64,
    pub(crate) text: String,
    pub(crate) sub: Option<String>,
}

const MAX_TIMESTAMPS_PER_LINE: usize = 16;

// ---------------------------------------------------------------------------
// GB18030 decoding (Win32 MultiByteToWideChar, dynamically resolved)
// ---------------------------------------------------------------------------
static MB2WC: AtomicUsize = AtomicUsize::new(0);

type MultiByteToWideCharFn = unsafe extern "system" fn(
    u32, u32, *const u8, i32, *mut u16, i32,
) -> i32;

const CP_GB18030: u32 = 54936;

unsafe fn mb2wc_resolver() -> Option<MultiByteToWideCharFn> {
    let cached = MB2WC.load(Ordering::Relaxed);
    if cached == usize::MAX {
        return None;
    }
    if cached != 0 {
        return Some(std::mem::transmute::<usize, MultiByteToWideCharFn>(cached));
    }
    use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress};
    let module: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
    let symbol = b"MultiByteToWideChar\0";
    let h = GetModuleHandleW(module.as_ptr());
    if h.is_null() {
        MB2WC.store(usize::MAX, Ordering::Relaxed);
        return None;
    }
    let addr = GetProcAddress(h, symbol.as_ptr() as *const i8) as usize;
    if addr == 0 {
        MB2WC.store(usize::MAX, Ordering::Relaxed);
        return None;
    }
    MB2WC.store(addr, Ordering::Relaxed);
    Some(std::mem::transmute::<usize, MultiByteToWideCharFn>(addr))
}

unsafe fn decode_gb18030(bytes: &[u8]) -> Option<String> {
    let f = mb2wc_resolver()?;
    let n = f(CP_GB18030, 0, bytes.as_ptr(), bytes.len() as i32, ptr::null_mut(), 0);
    if n <= 0 {
        return None;
    }
    let mut buf = vec![0u16; n as usize];
    let m = f(CP_GB18030, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), n);
    if m <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..m as usize]))
}

/// 解码歌词文件：去 BOM → UTF-8 → 失败回退 GB18030。
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    let decoded = unsafe { decode_gb18030(bytes) };
    decoded
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
        .trim_start_matches('\u{feff}')
        .to_owned()
}

// ---------------------------------------------------------------------------
// Timestamp parsing
// ---------------------------------------------------------------------------
pub(crate) fn parse_stamp(tag: &str) -> Option<u64> {
    let (m, rest) = tag.split_once(':')?;
    let minutes: u64 = m.trim().parse().ok()?;
    let mut parts = rest.split(['.', ':']);
    let sec_txt = parts.next()?.trim();
    let seconds: u64 = sec_txt.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = match parts.next() {
        None => 0,
        Some(frac) => {
            let digits: String = frac.chars().filter(|c| c.is_ascii_digit()).take(3).collect();
            if digits.is_empty() {
                return None;
            }
            let v: u64 = digits.parse().ok()?;
            match digits.len() {
                1 => v * 100,
                2 => v * 10,
                _ => v,
            }
        }
    };
    minutes.checked_mul(60_000)?.checked_add(seconds.checked_mul(1_000)?)?.checked_add(millis)
}

fn take_timestamp(input: &str) -> Option<(u64, &str)> {
    let rest = input.strip_prefix('[')?;
    let end = rest.find(']')?;
    let stamp = parse_stamp(&rest[..end])?;
    Some((stamp, &rest[end + 1..]))
}

fn scan_offset(text: &str) -> i64 {
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some(end) = rest.find(']') else { continue };
        let inner = &rest[..end];
        let Some(v) = inner.strip_prefix("offset:") else { continue };
        let v = v.trim();
        if let Ok(n) = v.parse::<i64>() {
            return n;
        }
    }
    0
}

/// 解析增强型逐字标签 `<mm:ss.xx>词`，只取拼出的文本（逐行模式不需要词时间）。
/// 含 `<` 但不是合法时间标签（如 `1<2`）返回 `None`，按普通文本处理。
fn strip_word_tags(content: &str) -> Option<String> {
    if !content.contains('<') {
        return None;
    }
    let mut out = String::new();
    let mut rest = content;
    let mut saw_tag = false;
    loop {
        let Some(open) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find('>')?;
        let stamp_text = &after[..close];
        parse_stamp(stamp_text)?;
        saw_tag = true;
        rest = &after[close + 1..];
    }
    if saw_tag {
        let trimmed = out.trim().to_owned();
        (!trimmed.is_empty()).then_some(trimmed)
    } else {
        None
    }
}

/// 拆内联翻译：`原文 / 翻译`、`原文／翻译`（斜杠两侧可不带空格），
/// 或原文与译文紧接在同一行（拉丁 ↔ CJK 任一方向）。
fn split_inline_translation(text: &str) -> (String, Option<String>) {
    let candidates: [&str; 3] = [" / ", "／", "/"];
    for sep in candidates {
        let Some((a, b)) = text.split_once(sep) else { continue };
        if b.contains(sep) {
            continue;
        }
        // 无空格的 "/" 只在两侧至少一边含 CJK 时才当翻译分隔符，
        // 避免把「24/7」「AC/DC」这类内容误拆。
        if sep == "/" && !(a.chars().any(is_cjk_char) || b.chars().any(is_cjk_char)) {
            continue;
        }
        let original = trim_translation_edge(a, true);
        let translated = trim_translation_edge(b, false);
        if !original.is_empty() && !translated.is_empty() {
            return (original.to_owned(), Some(translated.to_owned()));
        }
    }
    split_at_script_boundary(text)
}

/// 去掉原文末尾的括号/分隔符与译文外侧成对括号（如「中文 (English)」）。
fn trim_translation_edge(s: &str, left: bool) -> &str {
    let mut t = s.trim();
    if left {
        while let Some(c) = t.chars().last() {
            if matches!(c,
                '(' | '（' | '[' | '【' | '-' | '—' | '–' | ':' | '：'
                | ',' | '，' | '、' | '|' | '·') {
                t = t[..t.len() - c.len_utf8()].trim_end();
            } else {
                break;
            }
        }
    } else {
        while let Some(c) = t.chars().last() {
            let open = match c {
                ')' => '(',
                '）' => '（',
                ']' => '[',
                '】' => '【',
                _ => break,
            };
            if !t.chars().any(|x| x == open) {
                t = t[..t.len() - c.len_utf8()].trim_end();
            } else {
                break;
            }
        }
    }
    t
}

fn is_cjk_char(ch: char) -> bool {
    matches!(ch,
        '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
            | '\u{3040}'..='\u{30FF}' | '\u{AC00}'..='\u{D7AF}')
}

/// 「原文 + 译文拼在一行」：在首次拉丁 ↔ CJK 脚本切换处切一次。
/// - 拉丁 → CJK：原文至少两个拉丁字母（英文原词 + 中文翻译）；
/// - CJK → 拉丁：译文至少两个拉丁字母（中文原词 + 英文翻译）。
fn split_at_script_boundary(text: &str) -> (String, Option<String>) {
    let mut prev: Option<bool> = None;
    for (idx, ch) in text.char_indices() {
        let cur = if is_cjk_char(ch) {
            true
        } else if ch.is_ascii_alphabetic() {
            false
        } else {
            continue;
        };
        if let Some(p) = prev {
            if p != cur {
                let original = trim_translation_edge(&text[..idx], true);
                let translated = trim_translation_edge(&text[idx..], false);
                let ok = if p {
                    // CJK -> 拉丁
                    original.chars().any(is_cjk_char)
                        && translated.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2
                } else {
                    // 拉丁 -> CJK
                    original.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2
                        && translated.chars().any(is_cjk_char)
                };
                if ok {
                    return (original.to_owned(), Some(translated.to_owned()));
                }
            }
        }
        prev = Some(cur);
    }
    (text.to_owned(), None)
}

/// 解析 LRC 文本为逐行歌词（含可选翻译）。
pub(crate) fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let offset = scan_offset(text);
    let mut raw: Vec<(u64, String)> = Vec::new();
    let mut inline_subs: Vec<(u64, String)> = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let mut rest = line;
        let mut stamps: Vec<u64> = Vec::new();
        while stamps.len() < MAX_TIMESTAMPS_PER_LINE {
            let Some((stamp, tail)) = take_timestamp(rest) else { break };
            stamps.push(stamp);
            rest = tail;
        }
        if stamps.is_empty() {
            continue;
        }
        let content = rest.trim();
        if content.is_empty() {
            continue;
        }
        let plain = strip_word_tags(content).unwrap_or_else(|| content.to_owned());
        let (original, sub) = split_inline_translation(&plain);
        if original.is_empty() {
            continue;
        }
        for stamp in stamps {
            raw.push((stamp, original.clone()));
            if let Some(s) = &sub {
                inline_subs.push((stamp, s.clone()));
            }
        }
    }
    if raw.is_empty() {
        return Vec::new();
    }
    raw.sort_by_key(|x| x.0);
    if offset != 0 {
        for (t, _) in raw.iter_mut() {
            *t = (*t as i64 + offset).max(0) as u64;
        }
        for (t, _) in inline_subs.iter_mut() {
            *t = (*t as i64 + offset).max(0) as u64;
        }
    }

    // 同时间戳的第二行视为翻译；合并后丢弃重复行。
    let mut merged: Vec<LyricLine> = Vec::with_capacity(raw.len());
    for (t, text) in raw {
        let is_sub = merged
            .last()
            .is_some_and(|last| last.t == t && last.sub.is_none());
        if is_sub {
            if let Some(last) = merged.last_mut() {
                last.sub = Some(text);
            }
        } else {
            merged.push(LyricLine { t, text, sub: None });
        }
    }
    for (t, sub) in inline_subs {
        if let Some(line) = merged.iter_mut().find(|l| l.t == t) {
            if line.sub.is_none() {
                line.sub = Some(sub);
            }
        }
    }
    merged
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------
fn find_lrc(audio_path: &Path) -> Option<std::path::PathBuf> {
    let stem = audio_path.file_stem().and_then(|s| s.to_str())?;
    let dir = audio_path.parent()?;
    let direct = dir.join(format!("{}.lrc", stem));
    if direct.is_file() {
        return Some(direct);
    }
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let f = e.path();
        let is_lrc = f.extension().and_then(|x| x.to_str())
            .map(|x| x.eq_ignore_ascii_case("lrc")).unwrap_or(false);
        if !is_lrc {
            continue;
        }
        if f.file_stem().and_then(|x| x.to_str())
            .map(|x| x.eq_ignore_ascii_case(stem)).unwrap_or(false) {
            return Some(f);
        }
    }
    None
}

/// 读取同名 `.lrc`（大小写不敏感）；没有时再读内嵌歌词标签。
pub(crate) fn load_lrc(path: &str) -> Vec<LyricLine> {
    let p = Path::new(path);
    if let Some(lrc_path) = find_lrc(p) {
        if let Ok(bytes) = fs::read(&lrc_path) {
            let lines = parse_lrc(&decode_text(&bytes));
            if !lines.is_empty() {
                return lines;
            }
        }
    }
    match embedded_lrc(p) {
        Some(text) => parse_lrc(&text),
        None => Vec::new(),
    }
}

/// 内嵌歌词：FLAC 的 `LYRICS` Vorbis Comment，MP3 的 ID3v2 `USLT` 帧。
/// 只解析标签文本，优先 UTF-8，失败回退 GB18030 / UTF-16。
fn embedded_lrc(path: &Path) -> Option<String> {
    flac_lyrics(path).or_else(|| id3_uslt(path))
}

fn flac_lyrics(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut sig = [0u8; 4];
    f.read_exact(&mut sig).ok()?;
    if &sig != b"fLaC" { return None; }
    loop {
        let mut hdr = [0u8; 4];
        if f.read_exact(&mut hdr).is_err() { break; }
        let last = hdr[0] & 0x80 != 0;
        let typ = hdr[0] & 0x7f;
        let len = ((hdr[1] as usize) << 16) | ((hdr[2] as usize) << 8) | hdr[3] as usize;
        let start = f.stream_position().ok()?;
        if typ == 4 && len <= 2_000_000 {
            let mut b = vec![0u8; len];
            if f.read_exact(&mut b).is_err() { break; }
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
                        if let Some(v) = s.strip_prefix("LYRICS=") {
                            return Some(v.to_string());
                        }
                        p += n;
                    }
                }
            }
            f.seek(SeekFrom::Start(start + len as u64)).ok()?;
        } else {
            f.seek(SeekFrom::Start(start + len as u64)).ok()?;
        }
        if last { break; }
    }
    None
}

fn syncsafe(b: &[u8]) -> u32 {
    ((b[0] as u32 & 0x7f) << 21) | ((b[1] as u32 & 0x7f) << 14)
        | ((b[2] as u32 & 0x7f) << 7) | (b[3] as u32 & 0x7f)
}

fn decode_utf16(bytes: &[u8], le: bool) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let u = if le { u16::from_le_bytes([chunk[0], chunk[1]]) }
                else { u16::from_be_bytes([chunk[0], chunk[1]]) };
        if u != 0 && u != 0xFEFF {
            units.push(u);
        }
    }
    String::from_utf16_lossy(&units)
}

fn id3_uslt(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut h = [0u8; 10];
    f.read_exact(&mut h).ok()?;
    if &h[0..3] != b"ID3" || h[3] < 3 { return None; }
    let ver = h[3];
    let tag_end = 10 + syncsafe(&h[6..10]) as u64;
    let mut pos = 10;
    while pos + 10 <= tag_end {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut fh = [0u8; 10];
        f.read_exact(&mut fh).ok()?;
        if fh[0] == 0 { break; }
        let fsize = if ver == 4 { syncsafe(&fh[4..8]) as u64 }
                    else { u32::from_be_bytes([fh[4], fh[5], fh[6], fh[7]]) as u64 };
        if &fh[0..4] == b"USLT" && fsize > 7 && fsize <= 2_000_000 {
            let body = pos + 10;
            f.seek(SeekFrom::Start(body)).ok()?;
            let mut b = vec![0u8; fsize as usize];
            f.read_exact(&mut b).ok()?;
            let enc = b[0];
            let mut p = 1 + 3; // encoding + 3 字节语言码
            if enc == 1 || enc == 2 {
                while p + 1 < b.len() && !(b[p] == 0 && b[p+1] == 0) { p += 2; }
                p += 2;
                return Some(decode_utf16(&b[p..], enc == 1));
            } else {
                while p < b.len() && b[p] != 0 { p += 1; }
                p += 1;
                return Some(decode_text(&b[p..]));
            }
        }
        pos += 10 + fsize;
    }
    None
}

pub(crate) fn lyric_index(lines: &[LyricLine], ms: u64) -> i32 {
    // 行按 t 升序：分区点找最后一个 t <= ms（比线性扫描稳，长歌词也快）
    lines.partition_point(|l| l.t <= ms) as i32 - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lrc_parses_lines_and_translation() {
        let l = parse_lrc("[00:12.00]Hello / 你好\n[00:15.50]World\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].t, 12_000);
        assert_eq!(l[0].text, "Hello");
        assert_eq!(l[0].sub.as_deref(), Some("你好"));
        assert!(l[1].sub.is_none());
    }

    #[test]
    fn duplicate_timestamp_becomes_translation() {
        let l = parse_lrc("[00:10.00]Hello\n[00:10.00]你好\n[00:12.00]World\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].sub.as_deref(), Some("你好"));
    }

    #[test]
    fn offset_and_multi_stamps_and_word_tags() {
        let text = "[offset:-500]\n[00:20.00][00:10.00]后一句\n\
                    [00:01.00]<00:01.00>你<00:01.50>好\n";
        let l = parse_lrc(text);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].t, 500);
        assert_eq!(l[0].text, "你好");
        assert_eq!(l[1].t, 9_500);
        assert_eq!(l[2].t, 19_500);
    }

    #[test]
    fn overflow_timestamp_is_skipped() {
        let l = parse_lrc("[999999999999999:00]坏行\n[00:01.00]正常\n");
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].text, "正常");
    }

    #[test]
    fn latin_cjk_boundary_split() {
        let l = parse_lrc("[00:01.00]And I'll break the rules 我也会不顾一切\n");
        assert_eq!(l[0].text, "And I'll break the rules");
        assert_eq!(l[0].sub.as_deref(), Some("我也会不顾一切"));
    }

    #[test]
    fn cjk_latin_and_compact_slash_split() {
        let l = parse_lrc("[00:01.00]光年之外 Beyond the Light\n[00:02.00]光年之外/跨越星海\n[00:03.00]中文 (English translation)\n[00:04.00]24/7\n");
        assert_eq!(l[0].text, "光年之外");
        assert_eq!(l[0].sub.as_deref(), Some("Beyond the Light"));
        assert_eq!(l[1].text, "光年之外");
        assert_eq!(l[1].sub.as_deref(), Some("跨越星海"));
        assert_eq!(l[2].text, "中文");
        assert_eq!(l[2].sub.as_deref(), Some("English translation"));
        assert_eq!(l[3].text, "24/7");
        assert!(l[3].sub.is_none());
    }

    #[test]
    fn gbk_bytes_decode_to_chinese() {
        // "中文" 的 GBK 编码：D6 D0 CE C4
        let s = decode_text(&[0xD6, 0xD0, 0xCE, 0xC4]);
        assert_eq!(s, "中文");
    }

    #[test]
    fn lyric_index_uses_partition_point() {
        let l = parse_lrc("[00:01.00]a\n[00:03.00]b\n");
        assert_eq!(lyric_index(&l, 0), -1);
        assert_eq!(lyric_index(&l, 1_000), 0);
        assert_eq!(lyric_index(&l, 4_000), 1);
    }
}
