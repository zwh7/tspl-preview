//! 标签文档的中间表示（IR）。
//!
//! 解析器把 TSPL 源码转换为 [`LabelDocument`]，渲染器只依赖本模块，
//! 因此解析层与渲染层彼此独立，便于单独测试与扩展。

/// 一份 TSPL 文件解析后的完整文档，可包含多页（每个 `PRINT` 结束一页）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LabelDocument {
    pub pages: Vec<Page>,
}

/// 单页标签。
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// 标签宽度（毫米）
    pub width_mm: f32,
    /// 标签高度（毫米）
    pub height_mm: f32,
    /// 标签间隙（毫米），仅用于展示
    pub gap_mm: f32,
    /// `DIRECTION`：1 正常，0 旋转 180°
    pub direction: u8,
    /// `SHIFT` 垂直偏移（点）
    pub shift_y: f32,
    pub elements: Vec<Element>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            width_mm: 40.0,
            height_mm: 30.0,
            gap_mm: 2.0,
            direction: 1,
            shift_y: 0.0,
            elements: Vec::new(),
        }
    }
}

impl LabelDocument {
    /// 根据分辨率（dpi）换算页面尺寸（点）。
    pub fn page_size_dots(&self, page: &Page, dpi: u16) -> (f32, f32) {
        let dpm = dots_per_mm(dpi);
        (page.width_mm * dpm, page.height_mm * dpm)
    }
}

/// 每毫米的点数。
pub fn dots_per_mm(dpi: u16) -> f32 {
    dpi as f32 / 25.4
}

/// 页面上的一个绘图元素。`x`、`y` 为锚点（点），`rotation` 为逆时针角度。
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub line: usize,
    pub x: f32,
    pub y: f32,
    /// 0 / 90 / 180 / 270，逆时针
    pub rotation: u16,
    pub kind: ElementKind,
}

/// 元素类型及其参数。
#[derive(Debug, Clone, PartialEq)]
pub enum ElementKind {
    /// `TEXT`：单行（或显式 `\n` 分隔的多行）文本
    Text {
        font: FontSpec,
        content: String,
        /// 黑底白字
        inverse: bool,
    },
    /// `BLOCK`：在矩形区域内自动换行的文本
    Block {
        width: f32,
        height: f32,
        font: FontSpec,
        content: String,
    },
    /// `BARCODE`：一维条码
    Barcode {
        symbology: String,
        /// 条码高度（点，不含人眼可读字符）
        height: f32,
        /// 是否打印人眼可读字符
        readable: bool,
        narrow: f32,
        wide: f32,
        content: String,
    },
    /// `QRCODE`
    QrCode {
        ecc: Ecc,
        /// 单个模块的边长（点）
        cell_size: f32,
        content: String,
    },
    /// `LINE`
    Line {
        x2: f32,
        y2: f32,
        thickness: f32,
    },
    /// `BAR`（`filled = true`）与 `BOX`（`filled = false`）
    Rect {
        width: f32,
        height: f32,
        /// 边框线宽（仅 BOX）
        thickness: f32,
        filled: bool,
        /// 圆角半径（点，仅 BOX）
        radius: f32,
    },
    /// `BITMAP`：单色位图
    Bitmap {
        /// 每行字节数
        width_bytes: u32,
        height: u32,
        data: Vec<u8>,
    },
    /// `PUTBMP` / `PUTPCX`：图片文件
    Image {
        name: String,
        /// 像素尺寸（来自 BMP 头；无法读取时为 None）
        size: Option<(u32, u32)>,
        /// 文件内容（来自 DOWNLOAD 或本地文件）
        data: Option<Vec<u8>>,
    },
}

/// QR 纠错等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ecc {
    L,
    M,
    Q,
    H,
}

/// 字体及放大倍数。
#[derive(Debug, Clone, PartialEq)]
pub struct FontSpec {
    /// TSPL 字体名，如 `"3"`、`"TSS24.BF2"`、`"ARIAL.TTF"`
    pub name: String,
    pub x_mul: f32,
    pub y_mul: f32,
}

impl FontSpec {
    pub fn new(name: impl Into<String>, x_mul: f32, y_mul: f32) -> Self {
        Self {
            name: name.into(),
            x_mul,
            y_mul,
        }
    }

    /// 返回字体的近似度量（点）：ASCII 字符宽度、CJK 字符宽度、行高。
    pub fn metrics(&self) -> FontMetrics {
        super::fonts::metrics(&self.name)
    }
}

/// 字体度量（未乘放大倍数）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    pub ascii_w: f32,
    pub cjk_w: f32,
    pub height: f32,
    /// 是否为比例宽度字体（TTF）
    pub proportional: bool,
}

/// 文档中一个字符的宽度类别。
pub fn is_wide_char(c: char) -> bool {
    let cp = c as u32;
    // CJK 统一表意文字、假名、谚文、全角符号、CJK 符号
    (0x1100..=0x115F).contains(&cp)
        || (0x2E80..=0x303E).contains(&cp)
        || (0x3041..=0x33FF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0x4E00..=0x9FFF).contains(&cp)
        || (0xA000..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE30..=0xFE4F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x20000..=0x3FFFD).contains(&cp)
}

impl Element {
    /// 未旋转时元素占用的局部尺寸 `(宽, 高)`（点）。
    pub fn local_size(&self) -> (f32, f32) {
        match &self.kind {
            ElementKind::Text { font, content, .. } => text_size(content, font),
            ElementKind::Block { width, height, .. } => (*width, *height),
            ElementKind::Barcode {
                symbology,
                height,
                readable,
                narrow,
                wide,
                content,
                ..
            } => {
                let p = super::barcode::encode(symbology, content);
                let w = match &p {
                    Ok(p) => p.width_dots(*narrow, *wide),
                    Err(_) => (*narrow).max(1.0) * 40.0,
                };
                let text_h = if *readable { super::barcode::HUMAN_READABLE_HEIGHT } else { 0.0 };
                (w, height + text_h)
            }
            ElementKind::QrCode { ecc, cell_size, content } => {
                let n = super::qrcode::matrix(content, *ecc)
                    .map(|m| m.len() as f32)
                    .unwrap_or(21.0);
                (n * cell_size, n * cell_size)
            }
            ElementKind::Line { x2, y2, thickness } => {
                ((x2 - self.x).abs() + thickness, (y2 - self.y).abs() + thickness)
            }
            ElementKind::Rect { width, height, .. } => (*width, *height),
            ElementKind::Bitmap { width_bytes, height, .. } => {
                ((*width_bytes * 8) as f32, *height as f32)
            }
            ElementKind::Image { size, .. } => match size {
                Some((w, h)) => (*w as f32, *h as f32),
                None => (80.0, 60.0),
            },
        }
    }

    /// 把局部坐标 `(u, v)` 变换为页面坐标（应用旋转与锚点）。
    pub fn transform(&self, u: f32, v: f32) -> (f32, f32) {
        let (du, dv) = rotate(u, v, self.rotation);
        (self.x + du, self.y + dv)
    }

    /// 元素在页面上的轴对齐包围盒 `(min_x, min_y, max_x, max_y)`。
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let (w, h) = self.local_size();
        let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for (u, v) in corners {
            let (px, py) = self.transform(u, v);
            min_x = min_x.min(px);
            min_y = min_y.min(py);
            max_x = max_x.max(px);
            max_y = max_y.max(py);
        }
        (min_x, min_y, max_x, max_y)
    }

    /// 用于界面提示的元素描述。
    pub fn describe(&self) -> String {
        match &self.kind {
            ElementKind::Text { content, .. } => format!("TEXT \"{}\"", elide(content)),
            ElementKind::Block { content, .. } => format!("BLOCK \"{}\"", elide(content)),
            ElementKind::Barcode { symbology, content, .. } => {
                format!("BARCODE {} \"{}\"", symbology, elide(content))
            }
            ElementKind::QrCode { content, .. } => format!("QRCODE \"{}\"", elide(content)),
            ElementKind::Line { .. } => "LINE".into(),
            ElementKind::Rect { filled, .. } => if *filled { "BAR".into() } else { "BOX".into() },
            ElementKind::Bitmap { .. } => "BITMAP".into(),
            ElementKind::Image { name, .. } => format!("PUTBMP \"{}\"", name),
        }
    }
}

fn elide(s: &str) -> String {
    let s = s.replace('\n', "\\n");
    if s.chars().count() > 24 {
        let head: String = s.chars().take(22).collect();
        format!("{}…", head)
    } else {
        s
    }
}

/// 逆时针旋转（屏幕坐标系，y 轴向下）。
pub fn rotate(u: f32, v: f32, rotation: u16) -> (f32, f32) {
    match rotation {
        90 => (v, -u),
        180 => (-u, -v),
        270 => (-v, u),
        _ => (u, v),
    }
}

/// 计算 `TEXT` 的尺寸（点）。
pub fn text_size(content: &str, font: &FontSpec) -> (f32, f32) {
    let m = font.metrics();
    let mut max_w: f32 = 0.0;
    let mut lines: f32 = 0.0;
    for line in content.split('\n') {
        let mut w: f32 = 0.0;
        for c in line.chars() {
            w += if is_wide_char(c) { m.cjk_w } else { m.ascii_w };
        }
        max_w = max_w.max(w);
        lines += 1.0;
    }
    (max_w * font.x_mul, m.height * font.y_mul * lines)
}
