//! Pinyin search key generation (pure: std + `pinyin`).
//!
//! 每段文字只生成一条紧凑搜索串：逐字全拼 + 连写全拼 + 首字母，
//! 例如「稻香」→ `dao xiang dx daoxiang`。扫描/入库时算一次，查询期只做包含比较。
use pinyin::ToPinyin;

pub(crate) fn search_text(value: &str) -> String {
    let mut syllables: Vec<String> = Vec::new();
    for ch in value.chars() {
        if let Some(py) = ch.to_pinyin() {
            syllables.push(py.plain().to_owned());
        } else if ch.is_ascii_alphanumeric() {
            syllables.push(ch.to_ascii_lowercase().to_string());
        }
    }
    if syllables.is_empty() {
        return String::new();
    }
    let mut out = syllables.join(" ");
    out.push(' ');
    out.push_str(&syllables.concat());
    out.push(' ');
    out.extend(syllables.iter().filter_map(|s| s.chars().next()));
    out
}

/// 合并标题 / 歌手 / 专辑三条搜索串，用空格分隔避免首尾粘连。
pub(crate) fn combined(title: &str, artist: &str, album: &str) -> String {
    let mut out = String::new();
    for part in [title, artist, album] {
        let s = search_text(part);
        if !s.is_empty() {
            out.push_str(&s);
            out.push(' ');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_concat_and_initials_are_both_present() {
        let s = search_text("稻香");
        assert!(s.contains("dao"));
        assert!(s.contains("xiang"));
        assert!(s.contains("daoxiang"));
        assert!(s.contains("dx"));
    }

    #[test]
    fn ascii_keeps_letters_and_digits() {
        let s = search_text("One 2");
        assert!(s.contains("one"));
        assert!(s.contains("2"));
    }

    #[test]
    fn combined_keeps_each_field_searchable() {
        let s = combined("稻香", "周杰伦", "魔杰座");
        assert!(s.contains("zhou jie lun"));
        assert!(s.contains("zjl"));
        assert!(s.contains("mo jie zuo"));
    }
}
