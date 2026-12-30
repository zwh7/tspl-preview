//! TSPL 字体名到近似度量的映射。
//!
//! 打印机字体是专用点阵字体，预览无法逐点还原；这里按 TSC 手册给出的字体尺寸
//! 换算出每个字符的宽高，使布局（换行、对齐、占位）与实际打印一致。

use super::model::FontMetrics;

/// TSC 内置点阵字体 `1`~`8` 的尺寸（宽 × 高，点，203 dpi）。
const BITMAP_FONTS: [(u32, f32, f32); 8] = [
    (1, 8.0, 12.0),
    (2, 12.0, 16.0),
    (3, 16.0, 24.0),
    (4, 24.0, 32.0),
    (5, 32.0, 48.0),
    (6, 14.0, 19.0),
    (7, 21.0, 27.0),
    (8, 14.0, 25.0),
];

/// 可缩放中文点阵字体的默认高度（点）。
const DEFAULT_SCALABLE_HEIGHT: f32 = 24.0;

/// 返回字体名的近似度量。
pub fn metrics(name: &str) -> FontMetrics {
    let n = name.trim();
    let upper = n.to_ascii_uppercase();

    if let Ok(idx) = upper.parse::<u32>() {
        if let Some((_, w, h)) = BITMAP_FONTS.iter().find(|(i, _, _)| *i == idx) {
            return FontMetrics {
                ascii_w: *w,
                cjk_w: *w * 2.0,
                height: *h,
                proportional: false,
            };
        }
    }

    // 可缩放字体，如 TSS24.BF2 / TSS32.BF2 / TSS20.BF2
    if upper.starts_with("TSS") {
        let h = digits_after(&upper, 3)
            .unwrap_or(DEFAULT_SCALABLE_HEIGHT)
            .max(8.0);
        return FontMetrics {
            ascii_w: h / 2.0,
            cjk_w: h,
            height: h,
            proportional: false,
        };
    }

    // TTF 字体按比例宽度处理，使用 24 点作为近似行高
    if upper.ends_with(".TTF") || upper.contains("TTF") {
        return FontMetrics {
            ascii_w: 24.0 * 0.55,
            cjk_w: 24.0,
            height: 24.0,
            proportional: true,
        };
    }

    // 其余（CHR、GB24 等）视为 24 点中文点阵字体
    FontMetrics {
        ascii_w: DEFAULT_SCALABLE_HEIGHT / 2.0,
        cjk_w: DEFAULT_SCALABLE_HEIGHT,
        height: DEFAULT_SCALABLE_HEIGHT,
        proportional: false,
    }
}

/// 提取从 `start` 开始的数字，例如 `TSS24.BF2` → 24。
fn digits_after(s: &str, start: usize) -> Option<f32> {
    let rest = &s[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_font_sizes() {
        let m = metrics("3");
        assert_eq!((m.ascii_w, m.height), (16.0, 24.0));
        assert!(metrics("TSS24.BF2").cjk_w == 24.0);
        assert!(metrics("tss32.bf2").height == 32.0);
        assert!(metrics("ARIAL.TTF").proportional);
        assert!(!metrics("CHR").proportional);
    }
}
