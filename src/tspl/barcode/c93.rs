//! Code 93 编码（基本字符集，含 C、K 两个校验字符）。

use super::BarPattern;

/// 字符表：0-9 A-Z - . 空格 $ / + %，以及 4 个控制字符 a b c d 和停止符 *
const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%abcd*";
/// 9 位模块图案（高位在前，`1` 为条）；码表取自 zxing `Code93Reader.CHARACTER_ENCODINGS`。
const C93: [u16; 48] = [
    0x114, 0x148, 0x144, 0x142, 0x128, 0x124, 0x122, 0x150, 0x112, 0x10A,
    0x1A8, 0x1A4, 0x1A2, 0x194, 0x192, 0x18A, 0x168, 0x164, 0x162, 0x134,
    0x11A, 0x158, 0x14C, 0x146, 0x12C, 0x116, 0x1B4, 0x1B2, 0x1AC, 0x1A6,
    0x196, 0x19A, 0x16C, 0x166, 0x136, 0x13A, 0x12E, 0x1D4, 0x1D2, 0x1CA,
    0x16E, 0x176, 0x1AE, 0x126, 0x1DA, 0x1D6, 0x132, 0x15E,
];
const STOP: usize = 47;

pub fn encode(content: &str) -> Result<BarPattern, String> {
    let mut vals: Vec<usize> = Vec::new();
    for c in content.chars() {
        // 不允许用户直接输入控制字符与停止符
        let ok = c.is_ascii_digit() || c.is_ascii_uppercase() || matches!(c, '-' | '.' | ' ' | '$' | '/' | '+' | '%');
        match if ok { ALPHABET.find(c) } else { None } {
            Some(i) => vals.push(i),
            None => {
                return Err(format!(
                    "Code 93 不支持字符 {:?}（仅支持 0-9 A-Z - . 空格 $ / + %；Full ASCII 扩展暂未实现）",
                    c
                ))
            }
        }
    }
    if vals.is_empty() {
        return Err("条码内容为空".into());
    }

    // 校验字符 C：权重从 n 到 1
    let n = vals.len();
    let c = vals.iter().enumerate().map(|(i, v)| v * (n - i)).sum::<usize>() % 47;
    vals.push(c);
    // 校验字符 K：权重从 n+1 到 1
    let n = vals.len();
    let k = vals.iter().enumerate().map(|(i, v)| v * (n - i)).sum::<usize>() % 47;
    vals.push(k);

    let mut runs = Vec::new();
    push_char(&mut runs, C93[STOP]);
    for &v in &vals {
        push_char(&mut runs, C93[v]);
    }
    push_char(&mut runs, C93[STOP]);
    // 终止条
    runs.push((1.0, true));
    Ok(BarPattern::centered(content, runs, false))
}

fn push_char(runs: &mut Vec<(f32, bool)>, mask: u16) {
    for i in 0..9 {
        runs.push((1.0, (mask >> (8 - i)) & 1 == 1));
    }
    // 字符间的窄空
    runs.push((1.0, false));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_char_has_nine_modules() {
        let p = encode("A").unwrap();
        // (1 + 1 + 2 + 1) 个字符 × 10 + 终止条
        assert_eq!(p.runs.len(), 5 * 10 + 1);
        let total: f32 = p.runs.iter().map(|(w, _)| *w).sum();
        assert_eq!(total, 5.0 * 10.0 + 1.0);
    }

    #[test]
    fn rejects_lowercase() {
        assert!(encode("abc").is_err());
    }
}
