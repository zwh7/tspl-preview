//! 一维条码编码器。
//!
//! 每种码制一个文件，输出与打印机无关的"条/空"序列（[`BarPattern`]），
//! 渲染器再按 `narrow` / `wide` 参数换算为点。
//!
//! 码表来源：Code 128 / 39 / 93 / ITF 取自 zxing，Codabar 取自 python-barcode，
//! EAN / UPC 为 GS1 标准编码。
//!
//! ## 扩展新码制
//! 1. 新建 `barcode/<name>.rs`，实现 `pub fn encode(content: &str) -> Result<BarPattern, String>`；
//! 2. 在本文件的 `mod` 声明中注册模块；
//! 3. 在 [`encode`] 的 `match` 中增加码制名分支。

mod c128;
mod c39;
mod c93;
mod codabar;
mod ean;
mod itf;

/// 人眼可读字符的高度（点）。
pub const HUMAN_READABLE_HEIGHT: f32 = 16.0;

/// 条码图案：以"单位宽度"表示的条/空序列，尚未换算为点。
///
/// 宽度 1 表示窄元素；`two_width = true` 时宽度 2 表示宽元素（占 `wide` 点），
/// 否则宽度即模块数（每模块 `narrow` 点）。
#[derive(Debug, Clone, PartialEq)]
pub struct BarPattern {
    /// (宽度, 是否为条)，按从左到右排列。
    pub runs: Vec<(f32, bool)>,
    /// 是否采用窄/宽两种元素（Code 39、ITF、Codabar）。
    pub two_width: bool,
    /// 人眼可读文本分段：(文本, 中心位置)。位置以"单位"计（窄元素 1，宽元素 2），
    /// `None` 表示相对整个条码居中，负数表示位于左侧静区。
    pub text: Vec<(String, Option<f32>)>,
}

impl BarPattern {
    /// 以单段居中文本构造图案。
    pub fn centered(text: impl Into<String>, runs: Vec<(f32, bool)>, two_width: bool) -> Self {
        BarPattern {
            runs,
            two_width,
            text: vec![(text.into(), None)],
        }
    }

    fn unit(&self, w: f32, narrow: f32, wide: f32) -> f32 {
        if self.two_width {
            if w >= 1.5 { wide } else { narrow }
        } else {
            w * narrow
        }
    }

    /// 图案总宽度（点）。
    pub fn width_dots(&self, narrow: f32, wide: f32) -> f32 {
        self.runs.iter().map(|(w, _)| self.unit(*w, narrow, wide)).sum()
    }

    /// 每根条的 `(x, 宽)`（点）。
    pub fn bars_dots(&self, narrow: f32, wide: f32) -> Vec<(f32, f32)> {
        let mut x = 0.0;
        let mut bars = Vec::new();
        for (w, is_bar) in &self.runs {
            let w = self.unit(*w, narrow, wide);
            if *is_bar {
                bars.push((x, w));
            }
            x += w;
        }
        bars
    }

    /// 把"单位位置"换算为点。
    fn pos_dots(&self, units: f32, narrow: f32, wide: f32) -> f32 {
        if units < 0.0 {
            // 左侧静区按窄模块计
            return units * narrow;
        }
        let mut u = 0.0;
        let mut x = 0.0;
        for (w, _) in &self.runs {
            let wd = self.unit(*w, narrow, wide);
            if units <= u + w + 1e-6 {
                return x + (units - u) / w * wd;
            }
            u += w;
            x += wd;
        }
        x
    }

    /// 人眼可读文本分段：`(文本, 中心 x, 字号高度)`（点）。
    pub fn text_dots(&self, narrow: f32, wide: f32) -> Vec<(String, f32)> {
        let center = self.width_dots(narrow, wide) / 2.0;
        self.text
            .iter()
            .map(|(s, pos)| {
                let x = match pos {
                    None => center,
                    Some(u) => self.pos_dots(*u, narrow, wide),
                };
                (s.clone(), x)
            })
            .collect()
    }
}

/// 编码一维条码。`symbology` 为 TSPL `BARCODE` 的码制名（大小写不敏感）。
pub fn encode(symbology: &str, content: &str) -> Result<BarPattern, String> {
    let raw = symbology.trim();
    let s: String = raw.to_ascii_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let s = s.strip_prefix("CODE").unwrap_or(&s).to_string();

    match s.as_str() {
        "128" | "128M" | "128A" | "128B" | "128C" | "EAN128" | "GS1128" | "UCC128" => {
            c128::encode(content, &s)
        }
        "39" | "39C" | "39S" => c39::encode(content, s.ends_with('C')),
        "93" | "93C" => c93::encode(content),
        "EAN13" => ean::ean13(content),
        "EAN8" => ean::ean8(content),
        "UPCA" => ean::upca(content),
        "ITF" | "ITF25" | "I25" | "I2OF5" | "I25C" | "25" => itf::encode(content),
        "CODEBAR" | "NW7" => codabar::encode(content),
        "UPCE" => Err("UPC-E 码制暂未实现精确渲染".into()),
        "C25" | "C25C" | "C25I" | "C25IC" => Err("Industrial 2 of 5 (C25) 码制暂未实现精确渲染".into()),
        "MSI" | "MSIC" | "PLESSEY" | "POSTNET" | "11" | "TELEPEN" => {
            Err(format!("{} 码制暂未实现精确渲染", s))
        }
        "F39" | "F39C" => Err("Code 39 Full ASCII (F39) 暂未实现，请使用基本字符集（39）".into()),
        _ => Err(format!("未知码制 \"{}\"", raw)),
    }
}

/// 仅保留数字。
pub(crate) fn digits_only(content: &str) -> String {
    content.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// 把交替的宽度数组（从条开始）展开为 runs。
pub(crate) fn push_widths(runs: &mut Vec<(f32, bool)>, widths: &[u8]) {
    for (i, w) in widths.iter().enumerate() {
        runs.push((*w as f32, i % 2 == 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code128_auto_uses_c_for_leading_digits() {
        let p = encode("128", "123456").unwrap();
        // 起始 C、12、34、56、校验 → 5 个符号 × 6 + 停止符 7
        assert_eq!(p.runs.len(), 5 * 6 + 7);
    }

    #[test]
    fn code128_b_for_text() {
        let p = encode("128", "ABC").unwrap();
        // 起始 B、A、B、C、校验 → 5 个符号 × 6 + 停止符 7
        assert_eq!(p.runs.len(), 5 * 6 + 7);
    }

    #[test]
    fn code39_wraps_with_asterisks() {
        let p = encode("39", "ABC").unwrap();
        // (1 + 3 + 1) 个字符，每个 9 个元素 + 1 个窄空
        assert_eq!(p.runs.len(), 5 * 10);
        assert!(p.two_width);
    }

    #[test]
    fn ean13_has_95_modules() {
        let p = encode("EAN13", "4006381333931").unwrap();
        assert_eq!(p.width_dots(2.0, 5.0), 95.0 * 2.0);
    }

    #[test]
    fn ean13_autocompletes_check_digit() {
        let p = encode("EAN13", "400638133393").unwrap();
        assert_eq!(p.text[1].0, "006381");
        assert_eq!(p.text[2].0, "333931");
    }

    #[test]
    fn ean8_has_67_modules() {
        let p = encode("EAN8", "9638507").unwrap();
        assert_eq!(p.width_dots(1.0, 1.0), 67.0);
    }

    #[test]
    fn itf_pads_odd_length() {
        let p = encode("I25", "12345").unwrap();
        assert_eq!(p.text[0].0, "012345");
    }

    #[test]
    fn unknown_symbology_reports_error() {
        assert!(encode("FOO", "1").is_err());
    }

    #[test]
    fn human_readable_center_is_in_middle() {
        let p = encode("128", "ABC").unwrap();
        let t = p.text_dots(2.0, 5.0);
        assert!((t[0].1 - p.width_dots(2.0, 5.0) / 2.0).abs() < 1e-3);
    }
}
