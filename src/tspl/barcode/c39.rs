//! Code 39 编码（基本字符集，可选 mod 43 校验位）。

use super::BarPattern;

/// 字符表顺序与码表索引一致。
const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";
/// 9 位掩码（高位在前），`1` 表示宽元素；码表取自 zxing `Code39Reader.CHARACTER_ENCODINGS`。
const C39: [u16; 43] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064,
    0x109, 0x049, 0x148, 0x019, 0x118, 0x058, 0x00D, 0x10C, 0x04C, 0x01C,
    0x103, 0x043, 0x142, 0x013, 0x112, 0x052, 0x007, 0x106, 0x046, 0x016,
    0x181, 0x0C1, 0x1C0, 0x091, 0x190, 0x0D0, 0x085, 0x184, 0x0C4, 0x0A8,
    0x0A2, 0x08A, 0x02A,
];
/// 起止符 `*`
const ASTERISK: u16 = 0x094;

pub fn encode(content: &str, check: bool) -> Result<BarPattern, String> {
    let mut data: Vec<u16> = Vec::new();
    for c in content.chars() {
        match ALPHABET.find(c) {
            Some(i) => data.push(i as u16),
            None => {
                return Err(format!(
                    "Code 39 不支持字符 {:?}（仅支持 0-9 A-Z - . 空格 $ / + %）",
                    c
                ))
            }
        }
    }
    if data.is_empty() {
        return Err("条码内容为空".into());
    }
    if check {
        data.push(data.iter().sum::<u16>() % 43);
    }

    let mut runs = Vec::new();
    push_char(&mut runs, ASTERISK);
    for &d in &data {
        push_char(&mut runs, C39[d as usize]);
    }
    push_char(&mut runs, ASTERISK);

    let shown: String = data.iter().map(|&d| ALPHABET.chars().nth(d as usize).unwrap()).collect();
    Ok(BarPattern::centered(shown, runs, true))
}

fn push_char(runs: &mut Vec<(f32, bool)>, mask: u16) {
    for i in 0..9 {
        let wide = (mask >> (8 - i)) & 1 == 1;
        runs.push((if wide { 2.0 } else { 1.0 }, i % 2 == 0));
    }
    // 字符间的窄空
    runs.push((1.0, false));
}

/// 供测试使用：输出单字符的 9 元素宽度。
#[cfg(test)]
fn char_widths(c: char) -> Vec<f32> {
    let mut runs = Vec::new();
    push_char(&mut runs, C39[ALPHABET.find(c).unwrap()]);
    runs.truncate(9);
    runs.into_iter().map(|(w, _)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_narrow_narrow_narrow_wide_wide_narrow_wide_narrow_narrow() {
        assert_eq!(char_widths('0'), vec![1.0, 1.0, 1.0, 2.0, 2.0, 1.0, 2.0, 1.0, 1.0]);
    }

    #[test]
    fn rejects_lowercase() {
        assert!(encode("abc", false).is_err());
    }

    #[test]
    fn check_digit_appended() {
        let p = encode("AC", true).unwrap();
        // A=10, C=12 → 22 → 'M'
        assert_eq!(p.text[0].0, "ACM");
    }
}
