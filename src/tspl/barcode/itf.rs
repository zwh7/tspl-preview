//! Interleaved 2 of 5（ITF / I25）编码。

use super::{digits_only, BarPattern};

/// 每位数字 5 个元素（条 空 条 空 条），`true` 为宽元素。码表取自 zxing `ITFReader.PATTERNS`。
const DIGITS: [[bool; 5]; 10] = [
    [false, false, true, true, false],
    [true, false, false, false, true],
    [false, true, false, false, true],
    [true, true, false, false, false],
    [false, false, true, false, true],
    [true, false, true, false, false],
    [false, true, true, false, false],
    [false, false, false, true, true],
    [true, false, false, true, false],
    [false, true, false, true, false],
];

pub fn encode(content: &str) -> Result<BarPattern, String> {
    let mut s = digits_only(content);
    if s.is_empty() {
        return Err("ITF 条码内容必须为数字".into());
    }
    if s.len() % 2 == 1 {
        s.insert(0, '0');
    }

    let mut runs = Vec::new();
    // 起始符：窄条 窄空 窄条 窄空
    for _ in 0..2 {
        runs.push((1.0, true));
        runs.push((1.0, false));
    }
    for pair in s.as_bytes().chunks(2) {
        let a = DIGITS[(pair[0] - b'0') as usize];
        let b = DIGITS[(pair[1] - b'0') as usize];
        for k in 0..5 {
            runs.push((if a[k] { 2.0 } else { 1.0 }, true));
            runs.push((if b[k] { 2.0 } else { 1.0 }, false));
        }
    }
    // 终止符：宽条 窄空 窄条
    runs.push((2.0, true));
    runs.push((1.0, false));
    runs.push((1.0, true));
    Ok(BarPattern::centered(s, runs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digit_zero_is_narrow_narrow_wide_wide_narrow() {
        assert_eq!(DIGITS[0], [false, false, true, true, false]);
    }

    #[test]
    fn two_digits_have_four_start_five_pair_three_stop_elements() {
        let p = encode("12").unwrap();
        assert_eq!(p.runs.len(), 4 + 10 + 3);
    }
}
