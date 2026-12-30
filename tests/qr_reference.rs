//! 与 python-qrcode 生成的参考矩阵比对，验证 QR 编码全流程。
//!
//! `qr_reference.txt` 对每个用例给出 8 种掩码下的矩阵（由 `scripts/qr_ref.py` 生成）。
//! 本实现的矩阵必须与其中一种完全一致。掩码选择采用标准评分，参考库的评分实现与标准
//! 略有出入，因此只要求"等于其中一种"。

use tspl_preview::tspl::model::Ecc;
use tspl_preview::tspl::qrcode;

const CASES: [(&str, Ecc); 5] = [
    ("123456789012345678", Ecc::L),
    ("HELLO WORLD", Ecc::Q),
    ("https://example.com/abc", Ecc::M),
    ("中文二维码测试", Ecc::H),
    ("A1-b2_C3", Ecc::M),
];

#[test]
fn matches_python_qrcode_reference() {
    let mut lines = include_str!("qr_reference.txt").lines();
    let mut checked = 0;
    while let Some(header) = lines.next() {
        let parts: Vec<&str> = header.split_whitespace().collect();
        assert_eq!(parts[0], "CASE");
        let mask_idx = parts.iter().position(|p| *p == "mask").unwrap();
        let content = parts[1..mask_idx].join(" ");
        let mut size: usize = parts[parts.len() - 1].parse().unwrap();

        // 依次读取 8 种掩码下的矩阵
        let mut variants: Vec<Vec<String>> = Vec::new();
        for i in 0..8 {
            if i > 0 {
                let h = lines.next().unwrap();
                size = h.split_whitespace().last().unwrap().parse().unwrap();
            }
            variants.push((0..size).map(|_| lines.next().unwrap().to_string()).collect());
        }

        let (_, ecc) = CASES.iter().find(|(c, _)| *c == content).expect("未知用例");
        let mine = qrcode::matrix(&content, *ecc).unwrap();
        assert_eq!(mine.len(), size, "{}", content);

        // 找出差异最小的掩码
        let diffs: Vec<(usize, usize)> = variants
            .iter()
            .enumerate()
            .map(|(mask, m)| {
                let mut d = 0;
                for (r, row) in m.iter().enumerate() {
                    for (c, ch) in row.chars().enumerate() {
                        if (ch == '1') != mine[r][c] {
                            d += 1;
                        }
                    }
                }
                (mask, d)
            })
            .collect();
        let (mask, diff) = diffs.into_iter().min_by_key(|(_, d)| *d).unwrap();
        assert_eq!(diff, 0, "QR 与参考实现不一致：{}（最接近掩码 {}，{} 个模块不同）", content, mask, diff);
        checked += 1;
    }
    assert_eq!(checked, 5);
}
