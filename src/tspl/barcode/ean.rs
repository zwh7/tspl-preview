//! EAN-13 / EAN-8 / UPC-A 编码（GS1 标准）。

use super::{digits_only, BarPattern};

/// 左侧 L 编码（7 位，高位在前）；R 为其按位取反，G 为 R 的逆序。
const L: [u8; 10] = [0x0D, 0x19, 0x13, 0x3D, 0x23, 0x31, 0x2F, 0x3B, 0x37, 0x0B];
const R: [u8; 10] = [0x72, 0x66, 0x6C, 0x42, 0x5C, 0x4E, 0x50, 0x44, 0x48, 0x74];
const G: [u8; 10] = [0x27, 0x33, 0x1B, 0x21, 0x1D, 0x39, 0x05, 0x11, 0x09, 0x17];

/// EAN-13 首位数字决定左侧 6 位的 L/G 组合
const EAN13_PARITY: [&str; 10] = [
    "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL",
];

pub fn ean13(content: &str) -> Result<BarPattern, String> {
    let d = digits_with_check(content, 13)?;
    let mut runs = Vec::new();
    push(&mut runs, 0b101u32, 3);
    let parity = EAN13_PARITY[d[0] as usize].as_bytes();
    for i in 1..=6 {
        push(&mut runs, if parity[i - 1] == b'L' { L[d[i] as usize] } else { G[d[i] as usize] }, 7);
    }
    push(&mut runs, 0b01010u32, 5);
    for &v in &d[7..13] {
        push(&mut runs, u32::from(R[v as usize]), 7);
    }
    push(&mut runs, 0b101u32, 3);

    let s: String = d.iter().map(|v| v.to_string()).collect();
    Ok(BarPattern {
        runs,
        two_width: false,
        text: vec![
            (s[0..1].to_string(), Some(-4.0)),
            (s[1..7].to_string(), Some(24.0)),
            (s[7..13].to_string(), Some(71.0)),
        ],
    })
}

pub fn ean8(content: &str) -> Result<BarPattern, String> {
    let d = digits_with_check(content, 8)?;
    let mut runs = Vec::new();
    push(&mut runs, 0b101u32, 3);
    // EAN-8 左侧 4 位全部使用 L 编码（无奇偶变化）
    for &v in &d[0..4] {
        push(&mut runs, u32::from(L[v as usize]), 7);
    }
    push(&mut runs, 0b01010u32, 5);
    for &v in &d[4..8] {
        push(&mut runs, u32::from(R[v as usize]), 7);
    }
    push(&mut runs, 0b101u32, 3);
    let s: String = d.iter().map(|v| v.to_string()).collect();
    Ok(BarPattern {
        runs,
        two_width: false,
        text: vec![(s[0..4].to_string(), Some(17.0)), (s[4..8].to_string(), Some(50.0))],
    })
}

pub fn upca(content: &str) -> Result<BarPattern, String> {
    let d = digits_with_check(content, 12)?;
    if d[0] != 0 {
        return Err("UPC-A 的首位数字必须为 0".into());
    }
    let mut runs = Vec::new();
    push(&mut runs, 0b101u32, 3);
    for &v in &d[0..6] {
        push(&mut runs, u32::from(L[v as usize]), 7);
    }
    push(&mut runs, 0b01010u32, 5);
    for &v in &d[6..12] {
        push(&mut runs, u32::from(R[v as usize]), 7);
    }
    push(&mut runs, 0b101u32, 3);
    let s: String = d.iter().map(|v| v.to_string()).collect();
    Ok(BarPattern {
        runs,
        two_width: false,
        text: vec![
            (s[0..1].to_string(), Some(-4.0)),
            (s[1..6].to_string(), Some(24.0)),
            (s[6..11].to_string(), Some(71.0)),
            (s[11..12].to_string(), Some(99.0)),
        ],
    })
}

fn push(runs: &mut Vec<(f32, bool)>, bits: impl Into<u32>, len: usize) {
    let bits: u32 = bits.into();
    for i in 0..len {
        runs.push((1.0, (bits >> (len - 1 - i)) & 1 == 1));
    }
}

/// 解析数字串；长度为 `expected - 1` 时自动补校验位。
fn digits_with_check(content: &str, expected: usize) -> Result<Vec<u8>, String> {
    let s = digits_only(content);
    let mut d: Vec<u8> = s.bytes().map(|b| b - b'0').collect();
    if d.is_empty() {
        return Err("条码内容为空".into());
    }
    if d.len() == expected - 1 {
        d.push(check_digit(&d));
    }
    if d.len() != expected {
        return Err(format!("条码需要 {} 位数字，当前为 {} 位", expected, d.len()));
    }
    Ok(d)
}

/// GS1 校验位：自右向左交替乘以 3、1。
fn check_digit(d: &[u8]) -> u8 {
    let n = d.len();
    let sum: u32 = d
        .iter()
        .enumerate()
        .map(|(i, v)| *v as u32 * if (n - i) % 2 == 1 { 3 } else { 1 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_digit_matches_known_values() {
        // EAN-13 400638133393 → 1；EAN-8 9638507 → 4；UPC-A 03600029145 → 2
        assert_eq!(check_digit(&[4, 0, 0, 6, 3, 8, 1, 3, 3, 3, 9, 3]), 1);
        assert_eq!(check_digit(&[9, 6, 3, 8, 5, 0, 7]), 4);
        assert_eq!(check_digit(&[0, 3, 6, 0, 0, 0, 2, 9, 1, 4, 5]), 2);
    }

    #[test]
    fn derived_tables_are_consistent() {
        for i in 0..10 {
            assert_eq!(!L[i] & 0x7F, R[i]);
        }
    }

    #[test]
    fn rejects_wrong_length() {
        assert!(ean13("12345").is_err());
    }
}
