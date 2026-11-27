//! LRC 歌词解析（纯 std）。
#![allow(unused_imports)]

use std::path::Path;



// ---------------------------------------------------------------------------
// LRC: kept from the previous stage - only the active line is shown now, under
// the track info in the bottom bar.
// ---------------------------------------------------------------------------
pub(crate) fn parse_stamp(tag: &str) -> Option<u64> {
    let (m, rest) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let (s, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => match rest.split_once(':') {
            Some((s, f)) => (s, Some(f)),
            None => (rest, None),
        },
    };
    let s: u64 = s.trim().parse().ok()?;
    let frac_ms = match frac {
        None => 0,
        Some(f) => {
            let digits: String = f.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() { 0 } else {
                let take = digits.len().min(3);
                let v: u64 = digits[..take].parse().ok()?;
                match take { 1 => v * 100, 2 => v * 10, _ => v }
            }
        }
    };
    Some(m * 60_000 + s * 1000 + frac_ms)
}


pub(crate) fn parse_lrc(text: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut offset: i64 = 0;
    let mut offset_seen = false;
    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() { continue; }
        let mut rest = line;
        let mut stamps: Vec<u64> = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = &stripped[end + 1..];
            if let Some(ms) = parse_stamp(tag) {
                stamps.push(ms);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
                offset_seen = true;
            }
        }
        let body = rest.trim();
        if body.is_empty() || stamps.is_empty() { continue; }
        for ms in stamps {
            out.push((ms, body.to_string()));
        }
    }
    out.sort_by_key(|l| l.0);
    if offset_seen && offset != 0 {
        for l in out.iter_mut() {
            l.0 = (l.0 as i64 + offset).max(0) as u64;
        }
    }
    out
}


pub(crate) fn load_lrc(path: &str) -> Vec<(u64, String)> {
    let p = Path::new(path);
    let (Some(stem), Some(dir)) = (p.file_stem().and_then(|s| s.to_str()), p.parent()) else {
        return Vec::new();
    };
    let direct = dir.join(format!("{}.lrc", stem));
    if let Ok(bytes) = std::fs::read(&direct) {
        return parse_lrc(&String::from_utf8_lossy(&bytes));
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let f = e.path();
            let is_lrc = f.extension().and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("lrc")).unwrap_or(false);
            if !is_lrc { continue; }
            if f.file_stem().and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case(stem)).unwrap_or(false) {
                if let Ok(bytes) = std::fs::read(&f) {
                    return parse_lrc(&String::from_utf8_lossy(&bytes));
                }
            }
        }
    }
    Vec::new()
}


pub(crate) fn lyric_index(lines: &[(u64, String)], ms: u64) -> i32 {
    let mut idx = -1i32;
    for (i, (t, _)) in lines.iter().enumerate() {
        if *t <= ms { idx = i as i32 } else { break; }
    }
    idx
}
