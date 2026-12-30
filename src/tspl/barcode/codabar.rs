//! Codabar（NW-7）编码。码表取自 python-barcode `barcode.charsets.codabar`。

use super::BarPattern;

/// 7 个元素（条 空 条 空 条 空 条），大写为条、小写为空，`W/w` 为宽元素。
const CHARS: [(&str, &str); 16] = [
    ("0", "NnNnNwW"),
    ("1", "NnNnWwN"),
    ("2", "NnNwNnW"),
    ("3", "WwNnNnN"),
    ("4", "NnWnNwN"),
    ("5", "WnNnNwN"),
    ("6", "NwNnNnW"),
    ("7", "NwNnWnN"),
    ("8", "NwWnNnN"),
    ("9", "WnNwNnN"),
    ("-", "NnNwWnN"),
    ("$", "NnWwNnN"),
    (":", "WnNnWnW"),
    ("/", "WnWnNnW"),
    (".", "WnWnWnN"),
    ("+", "NnWnWnW"),
];
const START_STOP: [(&str, &str); 4] = [
    ("A", "NnWwNwN"),
    ("B", "NwNwNnW"),
    ("C", "NnNwNwW"),
    ("D", "NnNwWwN"),
];

fn is_start_stop(c: char) -> bool {
    matches!(c, 'A' | 'B' | 'C' | 'D')
}

pub fn encode(content: &str) -> Result<BarPattern, String> {
    let s = content.trim().to_ascii_uppercase();
    if s.is_empty() {
        return Err("Codabar 内容为空".into());
    }
    // 缺少起止符时自动补 A … A
    let mut full = s.clone();
    if !full.starts_with(is_start_stop) {
        full.insert(0, 'A');
    }
    if !full.ends_with(is_start_stop) {
        full.push('A');
    }

    let mut runs = Vec::new();
    for c in full.chars() {
        let pat = START_STOP
            .iter()
            .chain(CHARS.iter())
            .find(|(k, _)| k.chars().next() == Some(c))
            .map(|(_, p)| *p)
            .ok_or_else(|| format!("Codabar 不支持字符 {:?}", c))?;
        for p in pat.chars() {
            let wide = p == 'W' || p == 'w';
            let is_bar = p.is_ascii_uppercase();
            runs.push((if wide { 2.0 } else { 1.0 }, is_bar));
        }
        // 字符间的窄空
        runs.push((1.0, false));
    }
    Ok(BarPattern::centered(s, runs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_start_stop_when_missing() {
        let p = encode("1234").unwrap();
        // A 1 2 3 4 A → 6 个字符 × (7 + 1)
        assert_eq!(p.runs.len(), 6 * 8);
    }

    #[test]
    fn keeps_existing_start_stop() {
        let p = encode("B1234D").unwrap();
        assert_eq!(p.runs.len(), 6 * 8);
    }

    #[test]
    fn rejects_bad_char() {
        assert!(encode("12?4").is_err());
    }
}
