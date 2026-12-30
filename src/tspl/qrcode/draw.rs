//! 功能图形绘制、码字放置、掩码与格式信息。

use super::Ecc;

/// 对齐图案中心坐标。
pub fn alignment_pattern_positions(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let size = version * 4 + 17;
    let num_align = version / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        (version * 4 + num_align * 2 + 1) / (num_align * 2 - 2) * 2
    };
    let mut result = vec![6usize];
    let mut pos = size - 7;
    while result.len() < num_align {
        result.insert(1, pos);
        pos -= step;
    }
    result
}

fn set_function(m: &mut [Vec<bool>], f: &mut [Vec<bool>], x: usize, y: usize, dark: bool) {
    m[y][x] = dark;
    f[y][x] = true;
}

fn draw_finder_pattern(m: &mut [Vec<bool>], f: &mut [Vec<bool>], x: isize, y: isize) {
    let size = m.len() as isize;
    for dy in -4isize..=4isize {
        for dx in -4isize..=4isize {
            let (px, py) = (x + dx, y + dy);
            if px < 0 || px >= size || py < 0 || py >= size {
                continue;
            }
            let dist = dx.abs().max(dy.abs());
            set_function(m, f, px as usize, py as usize, dist != 2 && dist != 4);
        }
    }
}

fn draw_alignment_pattern(m: &mut [Vec<bool>], f: &mut [Vec<bool>], x: usize, y: usize) {
    for dy in -2isize..=2isize {
        for dx in -2isize..=2isize {
            let dist = dx.abs().max(dy.abs());
            set_function(m, f, (x as isize + dx) as usize, (y as isize + dy) as usize, dist != 1);
        }
    }
}

/// 绘制格式信息（纠错等级 + 掩码编号）。
pub fn draw_format_bits(m: &mut [Vec<bool>], f: &mut [Vec<bool>], ecc: Ecc, mask: u32) {
    let data = ecc_format_bits(ecc) << 3 | mask;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = ((data << 10) | rem) ^ 0x5412;
    let size = m.len();
    let bit = |i: usize| (bits >> i) & 1 == 1;

    // 左上角周围的第一份
    for i in 0..=5 {
        set_function(m, f, 8, i, bit(i));
    }
    set_function(m, f, 8, 7, bit(6));
    set_function(m, f, 8, 8, bit(7));
    set_function(m, f, 7, 8, bit(8));
    for i in 9..15 {
        set_function(m, f, 14 - i, 8, bit(i));
    }
    // 第二份
    for i in 0..8 {
        set_function(m, f, size - 1 - i, 8, bit(i));
    }
    for i in 8..15 {
        set_function(m, f, 8, size - 15 + i, bit(i));
    }
    // 固定的深色模块
    set_function(m, f, 8, size - 8, true);
}

fn ecc_format_bits(ecc: Ecc) -> u32 {
    match ecc {
        Ecc::L => 1,
        Ecc::M => 0,
        Ecc::Q => 3,
        Ecc::H => 2,
    }
}

fn draw_version(m: &mut [Vec<bool>], f: &mut [Vec<bool>], version: usize) {
    if version < 7 {
        return;
    }
    let mut rem = version as u32;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
    }
    let bits = (version as u32) << 12 | rem;
    let size = m.len();
    for i in 0..18 {
        let bit = (bits >> i) & 1 == 1;
        let a = size - 11 + i % 3;
        let b = i / 3;
        set_function(m, f, a, b, bit);
        set_function(m, f, b, a, bit);
    }
}

/// 绘制所有功能图形。
pub fn draw_function_patterns(m: &mut [Vec<bool>], f: &mut [Vec<bool>]) {
    let size = m.len();
    let version = (size - 17) / 4;
    // 时序图形
    for i in 0..size {
        set_function(m, f, 6, i, i % 2 == 0);
        set_function(m, f, i, 6, i % 2 == 0);
    }
    // 三个定位图形
    draw_finder_pattern(m, f, 3, 3);
    draw_finder_pattern(m, f, size as isize - 4, 3);
    draw_finder_pattern(m, f, 3, size as isize - 4);
    // 对齐图形（跳过与定位图形重叠的三个角）
    let align = alignment_pattern_positions(version);
    let n = align.len();
    for (i, &ax) in align.iter().enumerate() {
        for (j, &ay) in align.iter().enumerate() {
            let corner = (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0);
            if !corner {
                draw_alignment_pattern(m, f, ax, ay);
            }
        }
    }
    // 先用占位掩码绘制格式信息，标记其位置
    draw_format_bits(m, f, Ecc::M, 0);
    draw_version(m, f, version);
}

/// 把码字按锯齿形放入非功能模块。
pub fn draw_codewords(m: &mut [Vec<bool>], f: &[Vec<bool>], codewords: &[u8]) {
    let size = m.len();
    let total_bits = codewords.len() * 8;
    let mut i = 0usize;
    let mut right = size - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..size {
            for j in 0..2 {
                let x = right - j;
                let upward = ((right + 1) & 2) == 0;
                let y = if upward { size - 1 - vert } else { vert };
                if !f[y][x] && i < total_bits {
                    m[y][x] = (codewords[i / 8] >> (7 - (i % 8))) & 1 == 1;
                    i += 1;
                }
            }
        }
        // 防止 usize 下溢
        right = if right < 2 { 0 } else { right - 2 };
    }
}

fn mask_bit(mask: u32, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}

/// 对所有非功能模块应用掩码（异或，调用两次即撤销）。
pub fn apply_mask(m: &mut [Vec<bool>], f: &[Vec<bool>], mask: u32) {
    for (y, row) in m.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            if !f[y][x] && mask_bit(mask, x, y) {
                *cell = !*cell;
            }
        }
    }
}
