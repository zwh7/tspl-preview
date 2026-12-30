//! QR Code 编码器：支持数字 / 字母数字 / 字节模式，版本 1~40，纠错等级 L/M/Q/H。
//!
//! 实现依据 ISO/IEC 18004：Reed-Solomon 纠错（`reed_solomon`）、功能图形与掩码（`draw`）、
//! 掩码评分（`penalty`）。

mod draw;
mod penalty;
mod reed_solomon;

use super::model::Ecc;

/// 每个分组的纠错码字数（索引：纠错等级 × 版本 1~40）
const ECC_CODEWORDS_PER_BLOCK: [[u8; 41]; 4] = [
    // L
    [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // M
    [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    // Q
    [0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // H
    [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

/// 每个版本的分组数（索引：纠错等级 × 版本 1~40）
const NUM_ERROR_CORRECTION_BLOCKS: [[u8; 41]; 4] = [
    // L
    [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    // M
    [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    // Q
    [0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    // H
    [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./";

/// 编码为模块矩阵（`true` 为深色）。失败时返回错误说明。
pub fn matrix(content: &str, ecc: Ecc) -> Result<Vec<Vec<bool>>, String> {
    let (version, codewords) = encode(content, ecc)?;
    let size = version * 4 + 17;

    let mut modules = vec![vec![false; size]; size];
    let mut is_function = vec![vec![false; size]; size];
    draw::draw_function_patterns(&mut modules, &mut is_function);
    draw::draw_codewords(&mut modules, &is_function, &codewords);

    // 依次尝试 8 种掩码，取评分最低者
    let mut best_mask = 0;
    let mut best_score = i64::MAX;
    for mask in 0..8u32 {
        draw::apply_mask(&mut modules, &is_function, mask);
        draw::draw_format_bits(&mut modules, &mut is_function, ecc, mask);
        let score = i64::from(penalty::penalty_score(&modules));
        if score < best_score {
            best_score = score;
            best_mask = mask;
        }
        draw::apply_mask(&mut modules, &is_function, mask);
    }
    draw::draw_format_bits(&mut modules, &mut is_function, ecc, best_mask);
    draw::apply_mask(&mut modules, &is_function, best_mask);
    Ok(modules)
}

/// 编码数据并添加纠错，返回 `(版本, 完整码字)`。
fn encode(content: &str, ecc: Ecc) -> Result<(usize, Vec<u8>), String> {
    let segment = Segment::encode(content)?;
    let version = choose_version(&segment, ecc)?;
    let ei = ecc_index(ecc);
    let ecc_per_block = ECC_CODEWORDS_PER_BLOCK[ei][version] as usize;
    let num_blocks = NUM_ERROR_CORRECTION_BLOCKS[ei][version] as usize;
    let data_codewords = num_raw_data_modules(version) / 8 - ecc_per_block * num_blocks;

    let data = build_data_codewords(&segment, version, data_codewords)?;
    let codewords =
        reed_solomon::add_ecc_and_interleave(&data, version as u8, ecc_per_block, num_blocks);
    Ok((version, codewords))
}

/// 构造"数据码字"：模式 + 计数 + 数据 + 终止符 + 对齐 + 填充。
fn build_data_codewords(segment: &Segment, version: usize, data_codewords: usize) -> Result<Vec<u8>, String> {
    let mut bits = Vec::new();
    push_bits(&mut bits, segment.mode as u32, 4);
    push_bits(&mut bits, segment.count as u32, char_count_bits(segment.mode, version));
    bits.extend_from_slice(&segment.bits);

    let capacity = data_codewords * 8;
    if bits.len() > capacity {
        return Err("数据超出该版本容量".into());
    }
    bits.extend(std::iter::repeat_n(false, 4.min(capacity - bits.len())));
    if bits.len() % 8 != 0 {
        bits.extend(std::iter::repeat_n(false, 8 - bits.len() % 8));
    }
    let mut next_pad = 0xECu8;
    while bits.len() < capacity {
        push_byte(&mut bits, next_pad);
        next_pad = if next_pad == 0xEC { 0x11 } else { 0xEC };
    }
    Ok(to_bytes(&bits))
}

/// 指定版本与等级构造数据码字（含填充，不含纠错），供测试与扩展使用。
pub fn data_codewords(content: &str, ecc: Ecc, version: usize) -> Result<Vec<u8>, String> {
    let segment = Segment::encode(content)?;
    let ei = ecc_index(ecc);
    let ecc_per_block = ECC_CODEWORDS_PER_BLOCK[ei][version] as usize;
    let num_blocks = NUM_ERROR_CORRECTION_BLOCKS[ei][version] as usize;
    let data_codewords = num_raw_data_modules(version) / 8 - ecc_per_block * num_blocks;
    build_data_codewords(&segment, version, data_codewords)
}

/// 指定版本可用的数据模块数（位）。
fn num_raw_data_modules(version: usize) -> usize {
    let ver = version;
    let mut result = (16 * ver + 128) * ver + 64;
    if ver >= 2 {
        let num_align = ver / 7 + 2;
        result -= (25 * num_align - 10) * num_align - 55;
        if ver >= 7 {
            result -= 36;
        }
    }
    result
}

fn ecc_index(ecc: Ecc) -> usize {
    match ecc {
        Ecc::L => 0,
        Ecc::M => 1,
        Ecc::Q => 2,
        Ecc::H => 3,
    }
}

fn char_count_bits(mode: Mode, version: usize) -> usize {
    fn ranged(version: usize, low: usize, mid: usize, high: usize) -> usize {
        if version <= 9 {
            low
        } else if version <= 26 {
            mid
        } else {
            high
        }
    }
    match mode {
        Mode::Numeric => ranged(version, 10, 12, 14),
        Mode::Alphanumeric => ranged(version, 9, 11, 13),
        Mode::Byte => ranged(version, 8, 16, 16),
    }
}

fn choose_version(segment: &Segment, ecc: Ecc) -> Result<usize, String> {
    let ei = ecc_index(ecc);
    for version in 1..=40 {
        let ecc_total = ECC_CODEWORDS_PER_BLOCK[ei][version] as usize * NUM_ERROR_CORRECTION_BLOCKS[ei][version] as usize;
        let capacity = num_raw_data_modules(version) - ecc_total * 8;
        let needed = 4 + char_count_bits(segment.mode, version) + segment.bits.len();
        if needed <= capacity {
            return Ok(version);
        }
    }
    Err("QR 数据过长（超过版本 40 容量）".into())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Numeric = 1,
    Alphanumeric = 2,
    Byte = 4,
}

struct Segment {
    mode: Mode,
    /// 字符计数（字节模式为字节数）
    count: usize,
    /// 数据位（不含模式与计数头）
    bits: Vec<bool>,
}

impl Segment {
    fn encode(content: &str) -> Result<Self, String> {
        if content.is_empty() {
            return Err("QR 内容为空".into());
        }
        let mut bits = Vec::new();
        if content.bytes().all(|b| b.is_ascii_digit()) {
            let bytes = content.as_bytes();
            for chunk in bytes.chunks(3) {
                let n: u32 = chunk.iter().fold(0, |acc, &b| acc * 10 + u32::from(b - b'0'));
                push_bits(&mut bits, n, [4, 7, 10][chunk.len() - 1]);
            }
            Ok(Self { mode: Mode::Numeric, count: bytes.len(), bits })
        } else if content.chars().all(|c| ALPHANUMERIC.contains(c)) {
            let idx = |c: char| ALPHANUMERIC.find(c).unwrap() as u32;
            let chars: Vec<char> = content.chars().collect();
            for pair in chars.chunks(2) {
                if pair.len() == 2 {
                    push_bits(&mut bits, idx(pair[0]) * 45 + idx(pair[1]), 11);
                } else {
                    push_bits(&mut bits, idx(pair[0]), 6);
                }
            }
            Ok(Self { mode: Mode::Alphanumeric, count: chars.len(), bits })
        } else {
            let bytes = content.as_bytes();
            for &b in bytes {
                push_bits(&mut bits, u32::from(b), 8);
            }
            Ok(Self { mode: Mode::Byte, count: bytes.len(), bits })
        }
    }
}

fn push_bits(bits: &mut Vec<bool>, value: u32, len: usize) {
    for i in (0..len).rev() {
        bits.push((value >> i) & 1 == 1);
    }
}

fn push_byte(bits: &mut Vec<bool>, byte: u8) {
    push_bits(bits, u32::from(byte), 8);
}

fn to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks(8)
        .map(|chunk| chunk.iter().fold(0u8, |acc, &b| (acc << 1) | u8::from(b)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_data_codewords_match_iso_example() {
        // 经典示例：版本 1-M、数字模式 "01234567"
        let cw = data_codewords("01234567", Ecc::M, 1).unwrap();
        assert_eq!(
            cw,
            vec![0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11]
        );
    }

    #[test]
    fn version_1_is_21_modules() {
        let m = matrix("HELLO WORLD", Ecc::Q).unwrap();
        assert_eq!(m.len(), 21);
        assert_eq!(m[0].len(), 21);
    }

    #[test]
    fn finder_patterns_and_dark_module_are_present() {
        let m = matrix("HELLO WORLD", Ecc::Q).unwrap();
        let size = m.len();
        // 左上定位图形中心与分隔符
        assert!(m[3][3]);
        assert!(!m[3][5]);
        assert!(m[0][6]);
        assert!(!m[7][7]);
        // 固定深色模块
        assert!(m[size - 8][8]);
        // 时序图形在两个定位图形之间交替
        for i in 8..size - 8 {
            assert_eq!(m[6][i], i % 2 == 0, "timing row at {}", i);
            assert_eq!(m[i][6], i % 2 == 0, "timing col at {}", i);
        }
    }

    #[test]
    fn long_content_grows_version() {
        let short = matrix("HELLO WORLD", Ecc::Q).unwrap();
        let long = matrix(&"A".repeat(200), Ecc::L).unwrap();
        assert!(long.len() > short.len());
    }

    #[test]
    fn utf8_content_uses_byte_mode() {
        let m = matrix("中文二维码", Ecc::M).unwrap();
        assert!(m.len() >= 21);
    }

    #[test]
    fn too_long_content_is_rejected() {
        assert!(matrix(&"A".repeat(4000), Ecc::H).is_err());
    }

    #[test]
    fn alignment_positions() {
        assert_eq!(draw::alignment_pattern_positions(1), Vec::<usize>::new());
        assert_eq!(draw::alignment_pattern_positions(7), vec![6, 22, 38]);
        assert_eq!(draw::alignment_pattern_positions(10), vec![6, 28, 50]);
    }
}
