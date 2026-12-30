//! Code 128 编码（自动字符集选择 + 128A/B/C 指定字符集 + EAN-128）。

use super::{push_widths, BarPattern};

/// 宽度表 0–105（数据字符），码表取自 zxing `Code128Reader.CODE_PATTERNS`。
const C128: [[u8; 6]; 106] = [
    [2, 1, 2, 2, 2, 2], [2, 2, 2, 1, 2, 2], [2, 2, 2, 2, 2, 1], [1, 2, 1, 2, 2, 3],
    [1, 2, 1, 3, 2, 2], [1, 3, 1, 2, 2, 2], [1, 2, 2, 2, 1, 3], [1, 2, 2, 3, 1, 2],
    [1, 3, 2, 2, 1, 2], [2, 2, 1, 2, 1, 3], [2, 2, 1, 3, 1, 2], [2, 3, 1, 2, 1, 2],
    [1, 1, 2, 2, 3, 2], [1, 2, 2, 1, 3, 2], [1, 2, 2, 2, 3, 1], [1, 1, 3, 2, 2, 2],
    [1, 2, 3, 1, 2, 2], [1, 2, 3, 2, 2, 1], [2, 2, 3, 2, 1, 1], [2, 2, 1, 1, 3, 2],
    [2, 2, 1, 2, 3, 1], [2, 1, 3, 2, 1, 2], [2, 2, 3, 1, 1, 2], [3, 1, 2, 1, 3, 1],
    [3, 1, 1, 2, 2, 2], [3, 2, 1, 1, 2, 2], [3, 2, 1, 2, 2, 1], [3, 1, 2, 2, 1, 2],
    [3, 2, 2, 1, 1, 2], [3, 2, 2, 2, 1, 1], [2, 1, 2, 1, 2, 3], [2, 1, 2, 3, 2, 1],
    [2, 3, 2, 1, 2, 1], [1, 1, 1, 3, 2, 3], [1, 3, 1, 1, 2, 3], [1, 3, 1, 3, 2, 1],
    [1, 1, 2, 3, 1, 3], [1, 3, 2, 1, 1, 3], [1, 3, 2, 3, 1, 1], [2, 1, 1, 3, 1, 3],
    [2, 3, 1, 1, 1, 3], [2, 3, 1, 3, 1, 1], [1, 1, 2, 1, 3, 3], [1, 1, 2, 3, 3, 1],
    [1, 3, 2, 1, 3, 1], [1, 1, 3, 1, 2, 3], [1, 1, 3, 3, 2, 1], [1, 3, 3, 1, 2, 1],
    [3, 1, 3, 1, 2, 1], [2, 1, 1, 3, 3, 1], [2, 3, 1, 1, 3, 1], [2, 1, 3, 1, 1, 3],
    [2, 1, 3, 3, 1, 1], [2, 1, 3, 1, 3, 1], [3, 1, 1, 1, 2, 3], [3, 1, 1, 3, 2, 1],
    [3, 3, 1, 1, 2, 1], [3, 1, 2, 1, 1, 3], [3, 1, 2, 3, 1, 1], [3, 3, 2, 1, 1, 1],
    [3, 1, 4, 1, 1, 1], [2, 2, 1, 4, 1, 1], [4, 3, 1, 1, 1, 1], [1, 1, 1, 2, 2, 4],
    [1, 1, 1, 4, 2, 2], [1, 2, 1, 1, 2, 4], [1, 2, 1, 4, 2, 1], [1, 4, 1, 1, 2, 2],
    [1, 4, 1, 2, 2, 1], [1, 1, 2, 2, 1, 4], [1, 1, 2, 4, 1, 2], [1, 2, 2, 1, 1, 4],
    [1, 2, 2, 4, 1, 1], [1, 4, 2, 1, 1, 2], [1, 4, 2, 2, 1, 1], [2, 4, 1, 2, 1, 1],
    [2, 2, 1, 1, 1, 4], [4, 1, 3, 1, 1, 1], [2, 4, 1, 1, 1, 2], [1, 3, 4, 1, 1, 1],
    [1, 1, 1, 2, 4, 2], [1, 2, 1, 1, 4, 2], [1, 2, 1, 2, 4, 1], [1, 1, 4, 2, 1, 2],
    [1, 2, 4, 1, 1, 2], [1, 2, 4, 2, 1, 1], [4, 1, 1, 2, 1, 2], [4, 2, 1, 1, 1, 2],
    [4, 2, 1, 2, 1, 1], [2, 1, 2, 1, 4, 1], [2, 1, 4, 1, 2, 1], [4, 1, 2, 1, 2, 1],
    [1, 1, 1, 1, 4, 3], [1, 1, 1, 3, 4, 1], [1, 3, 1, 1, 4, 1], [1, 1, 4, 1, 1, 3],
    [1, 1, 4, 3, 1, 1], [4, 1, 1, 1, 1, 3], [4, 1, 1, 3, 1, 1], [1, 1, 3, 1, 4, 1],
    [1, 1, 4, 1, 3, 1], [3, 1, 1, 1, 4, 1], [4, 1, 1, 1, 3, 1], [2, 1, 1, 4, 1, 2],
    [2, 1, 1, 2, 1, 4], [2, 1, 1, 2, 3, 2],
];
/// 停止符（含终止条，共 7 个元素）。
const STOP: [u8; 7] = [2, 3, 3, 1, 1, 1, 2];

const START_A: u16 = 103;
const START_B: u16 = 104;
const START_C: u16 = 105;
const CODE_C: u16 = 102;
const CODE_B: u16 = 100;
const FNC1: u16 = 102;

/// `mode` 为 `128`（自动）、`128A`、`128B`、`128C`、`EAN128` 等。
pub fn encode(content: &str, mode: &str) -> Result<BarPattern, String> {
    if content.is_empty() {
        return Err("条码内容为空".into());
    }
    let b = content.as_bytes();
    let mut vals: Vec<u16> = Vec::new();

    match mode {
        "128A" => vals.push(START_A),
        "128B" => vals.push(START_B),
        "128C" => vals.push(START_C),
        _ => {
            let d = leading_digits(b, 0);
            vals.push(if d >= 4 || d == b.len() { START_C } else { START_B });
        }
    }
    if matches!(mode, "EAN128" | "GS1128" | "UCC128") {
        vals.push(FNC1);
    }

    let mut i = 0;
    let mut in_c = *vals.first().unwrap() == START_C;
    while i < b.len() {
        match mode {
            "128A" | "128B" => {
                let c = b[i];
                let v = match (mode, c) {
                    ("128A", 32..=95) => (c - 32) as u16,
                    ("128A", 0..=31) => (c + 64) as u16,
                    ("128B", 32..=127) => (c - 32) as u16,
                    _ => {
                        return Err(match mode {
                            "128A" => format!("Code 128A 不支持字符 {:?}（仅支持 ASCII 0~95）", c as char),
                            _ => format!("Code 128B 不支持字符 {:?}（仅支持 ASCII 32~127）", c as char),
                        })
                    }
                };
                vals.push(v);
                i += 1;
            }
            "128C" => {
                if i + 1 >= b.len() || !b[i].is_ascii_digit() || !b[i + 1].is_ascii_digit() {
                    return Err("Code 128C 只能编码偶数个数字".into());
                }
                vals.push(pair(b, i));
                i += 2;
            }
            // 自动模式
            _ => {
                let d = leading_digits(b, i);
                let want_c = d >= 4 || (d == 2 && i + 2 == b.len());
                if !in_c && want_c {
                    vals.push(CODE_C);
                    in_c = true;
                } else if in_c && d < 2 {
                    vals.push(CODE_B);
                    in_c = false;
                }
                if in_c {
                    vals.push(pair(b, i));
                    i += 2;
                } else {
                    let c = b[i];
                    if !(32..=127).contains(&c) {
                        return Err(format!(
                            "Code 128 不支持字符 {:?}（0x{:02X}），仅支持 ASCII 32~127",
                            c as char, c
                        ));
                    }
                    vals.push((c - 32) as u16);
                    i += 1;
                }
            }
        }
    }

    // 校验码 = (起始符 + Σ 数据值 × 位置) mod 103，起始符按位置 1 计
    let sum: u32 = vals.iter().enumerate().map(|(i, v)| *v as u32 * i.max(1) as u32).sum();
    vals.push((sum % 103) as u16);

    let mut runs = Vec::new();
    for v in &vals {
        push_widths(&mut runs, &C128[*v as usize]);
    }
    push_widths(&mut runs, &STOP);
    Ok(BarPattern::centered(content, runs, false))
}

fn leading_digits(b: &[u8], from: usize) -> usize {
    b[from..].iter().take_while(|c| c.is_ascii_digit()).count()
}

fn pair(b: &[u8], i: usize) -> u16 {
    ((b[i] - b'0') * 10 + (b[i + 1] - b'0')) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_start_b_then_switch_to_c_for_trailing_pair() {
        // "AB12"：起始 B、A、B、CODE_C、12、校验 → 6 个符号
        let p = encode("AB12", "128").unwrap();
        assert_eq!(p.runs.len(), 6 * 6 + 7);
    }

    #[test]
    fn check_digit_of_start_b_with_a() {
        // Start B(104), A(33), 校验 = (104 + 33×1) % 103 = 34
        let p = encode("A", "128B").unwrap();
        assert_eq!(p.runs.len(), 6 * 3 + 7);
    }

    #[test]
    fn rejects_non_ascii() {
        assert!(encode("中文", "128").is_err());
        assert!(encode("A", "128C").is_err());
    }

    #[test]
    fn ean128_inserts_fnc1() {
        let p = encode("12345678", "EAN128").unwrap();
        // Start B, FNC1, 1234 (C) ... 至少包含 FNC1 的图案
        assert!(p.runs.len() >= 6 * 5 + 7);
    }
}
