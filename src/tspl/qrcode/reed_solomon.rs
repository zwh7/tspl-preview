//! GF(256) 运算与 Reed-Solomon 纠错码，以及码字分组交错。

/// GF(256) 乘法，模 0x11D（俄罗斯农夫乘法）。
fn mul(x: u8, y: u8) -> u8 {
    let (x, y) = (x as u32, y as u32);
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((y >> i) & 1) * x;
    }
    z as u8
}

/// 计算次数为 `degree` 的生成多项式系数（不含首项，从高次到低次）。
fn divisor(degree: usize) -> Vec<u8> {
    debug_assert!((1..=255).contains(&degree));
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..result.len() {
            result[j] = mul(result[j], root);
            if j + 1 < result.len() {
                result[j] ^= result[j + 1];
            }
        }
        root = mul(root, 0x02);
    }
    result
}

/// 计算数据多项式除以生成多项式的余数。
fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ result[0];
        result.remove(0);
        result.push(0);
        for (i, r) in result.iter_mut().enumerate() {
            *r ^= mul(divisor[i], factor);
        }
    }
    result
}

/// 为数据码字添加纠错码并按标准交错。
///
/// 参数：`version` 版本号，`ecc_per_block` 每组纠错码字数，`num_blocks` 分组数。
pub fn add_ecc_and_interleave(
    data: &[u8],
    version: u8,
    ecc_per_block: usize,
    num_blocks: usize,
) -> Vec<u8> {
    let raw_codewords = super::num_raw_data_modules(version as usize) / 8;
    let num_short_blocks = num_blocks - raw_codewords % num_blocks;
    let short_block_len = raw_codewords / num_blocks;

    let div = divisor(ecc_per_block);
    let mut blocks: Vec<&[u8]> = Vec::with_capacity(num_blocks);
    let mut eccs: Vec<Vec<u8>> = Vec::with_capacity(num_blocks);
    let mut k = 0;
    for i in 0..num_blocks {
        let len = short_block_len - ecc_per_block + usize::from(i >= num_short_blocks);
        let block = &data[k..k + len];
        blocks.push(block);
        eccs.push(remainder(block, &div));
        k += len;
    }

    let mut result = Vec::with_capacity(raw_codewords);
    // 数据码字（长分组多出的最后一个码字除外）
    for i in 0..short_block_len - ecc_per_block {
        for block in &blocks {
            result.push(block[i]);
        }
    }
    // 长分组的最后一个码字
    for block in &blocks[num_short_blocks..] {
        result.push(block[short_block_len - ecc_per_block]);
    }
    // 纠错码字
    for i in 0..ecc_per_block {
        for ecc in &eccs {
            result.push(ecc[i]);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gf_multiplication_examples() {
        assert_eq!(mul(0x57, 0x83), 0x31); // 0x57·0x83 = x^5+x^4+1
        assert_eq!(mul(1, 255), 255);
    }

    #[test]
    fn remainder_of_complete_codeword_is_zero() {
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80];
        let div = divisor(10);
        let ecc = remainder(&data, &div);
        assert_eq!(ecc.len(), 10);
        let mut full = data.to_vec();
        full.extend_from_slice(&ecc);
        assert!(remainder(&full, &div).iter().all(|&b| b == 0));
    }
}
