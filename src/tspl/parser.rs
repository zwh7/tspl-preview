//! 语义解析：把 [`RawCommand`] 序列转换为 [`LabelDocument`]，并收集诊断信息。
//!
//! ## 扩展新指令
//! 1. 在本文件新增处理函数 `fn xxx(ctx: &mut ParseCtx, cmd: &RawCommand)`；
//! 2. 在 [`HANDLERS`] 中登记 `("XXX", xxx)`。
//!
//! 处理函数通过 `ctx` 读写页面状态（尺寸、原点、已下载文件等），调用 `ctx.push` 添加元素，
//! 调用 `ctx.error / ctx.warn / ctx.info` 记录诊断。任何单条指令出错都不会中断整体解析。

use std::collections::HashMap;
use std::mem;
use std::path::{Path, PathBuf};

use super::lexer::{Arg, RawCommand};
use super::model::{Ecc, Element, ElementKind, FontSpec, LabelDocument, Page};

/// 诊断级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// 一条诊断信息。
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// 行号（从 1 开始）
    pub line: usize,
    pub message: String,
}

/// 解析结果：文档 + 诊断列表。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParseResult {
    pub doc: LabelDocument,
    pub diagnostics: Vec<Diagnostic>,
}

/// 解析 TSPL 源码。
pub fn parse(source: &str) -> ParseResult {
    parse_with(source, None)
}

/// 解析 TSPL 源码；`base_dir` 用于解析 `PUTBMP` 引用的相对路径图片。
pub fn parse_with(source: &str, base_dir: Option<&Path>) -> ParseResult {
    let mut ctx = ParseCtx::new(base_dir);
    for cmd in super::lexer::lex(source) {
        ctx.dispatch(&cmd);
    }
    ctx.finish()
}

/// 解析过程中的上下文。
pub struct ParseCtx {
    /// 正在编辑的页面
    page: Page,
    /// 已完成的页面（由 PRINT 结束）
    pages: Vec<Page>,
    /// `REFERENCE` 坐标原点
    origin: (f32, f32),
    base_dir: Option<PathBuf>,
    /// `DOWNLOAD` 下载到打印机内存的文件
    drive: HashMap<String, Vec<u8>>,
    diagnostics: Vec<Diagnostic>,
    saw_size: bool,
    page_index: usize,
}

/// 命令注册表：命令名 → 处理函数。
type Handler = fn(&mut ParseCtx, &RawCommand);

#[rustfmt::skip]
const HANDLERS: &[(&str, Handler)] = &[
    ("SIZE", size),
    ("GAP", gap),
    ("BLINE", gap),
    ("DIRECTION", direction),
    ("REFERENCE", reference),
    ("SHIFT", shift),
    ("CLS", cls),
    ("PRINT", print),
    ("TEXT", text),
    ("BLOCK", block),
    ("BARCODE", barcode),
    ("QRCODE", qrcode),
    ("LINE", line),
    ("BOX", box_cmd),
    ("BAR", bar),
    ("BITMAP", bitmap),
    ("PUTBMP", putbmp),
    ("DOWNLOAD", download),
];

/// 对预览无影响、静默忽略的指令。
#[rustfmt::skip]
const IGNORED: &[&str] = &[
    "SPEED", "DENSITY", "SET", "CODEPAGE", "COUNTRY", "OFFSET", "FEED", "BACKFEED", "BACKUP",
    "FORMFEED", "HOME", "SOUND", "BEEP", "CUT", "LIMITFEED", "SELFTEST", "DELAY", "EOP",
    "AUTODETECT", "GAPDETECT", "BLINEDETECT", "NOFLASH", "HEAD", "DATE", "TIME",
];

/// 已知但尚未实现、需要提示的指令。
#[rustfmt::skip]
const UNSUPPORTED: &[&str] = &[
    "PDF417", "DMATRIX", "MAXICODE", "ERASE", "REVERSE", "PUTPCX", "DFONT", "FONT",
];

impl ParseCtx {
    fn new(base_dir: Option<&Path>) -> Self {
        Self {
            page: Page::default(),
            pages: Vec::new(),
            origin: (0.0, 0.0),
            base_dir: base_dir.map(|p| p.to_path_buf()),
            drive: HashMap::new(),
            diagnostics: Vec::new(),
            saw_size: false,
            page_index: 1,
        }
    }

    fn dispatch(&mut self, cmd: &RawCommand) {
        let name = cmd.name.as_str();
        if name.is_empty() {
            return; // 变量赋值、BASIC 语句等
        }
        if let Some((_, handler)) = HANDLERS.iter().find(|(n, _)| *n == name) {
            handler(self, cmd);
        } else if UNSUPPORTED.contains(&name) {
            self.warn(cmd, format!("指令 {} 暂不支持预览，已跳过", name));
        } else if IGNORED.contains(&name) || name.starts_with('~') {
            // 打印机设置类指令，不影响版面
        } else {
            self.warn(cmd, format!("未识别的指令 {}，已跳过", name));
        }
    }

    fn finish(mut self) -> ParseResult {
        // 最后一页：有内容或整个文件只有这一页时保留
        if !self.saw_size {
            self.info(0, "未定义 SIZE，默认按 40 × 30 mm 预览");
        }
        // 最后一页：有内容或整个文件只有这一页时保留
        if !self.page.elements.is_empty() || self.pages.is_empty() {
            self.pages.push(self.page);
        }
        ParseResult {
            doc: LabelDocument { pages: self.pages },
            diagnostics: self.diagnostics,
        }
    }

    // ---- 诊断 ----

    fn error(&mut self, cmd: &RawCommand, msg: impl Into<String>) {
        self.diagnostics.push(Diagnostic { severity: Severity::Error, line: cmd.line, message: msg.into() });
    }
    fn warn(&mut self, cmd: &RawCommand, msg: impl Into<String>) {
        self.diagnostics.push(Diagnostic { severity: Severity::Warning, line: cmd.line, message: msg.into() });
    }
    fn info(&mut self, line: usize, msg: impl Into<String>) {
        self.diagnostics.push(Diagnostic { severity: Severity::Info, line, message: msg.into() });
    }

    // ---- 元素 ----

    /// 添加元素（自动应用 `REFERENCE` 原点）。
    fn push(&mut self, mut el: Element) {
        el.x += self.origin.0;
        el.y += self.origin.1;
        if let ElementKind::Line { x2, y2, .. } = &mut el.kind {
            *x2 += self.origin.0;
            *y2 += self.origin.1;
        }
        self.page.elements.push(el);
    }
}

// ---------------------------------------------------------------------------
// 参数读取辅助
// ---------------------------------------------------------------------------

fn num(args: &[Arg], i: usize) -> Option<f32> {
    args.get(i).and_then(Arg::as_f64).map(|v| v as f32)
}

/// 字符串参数；未加引号的纯数字也会被接受为文本。
fn text_arg(args: &[Arg], i: usize) -> Option<String> {
    match args.get(i)? {
        Arg::Str(s) | Arg::Word(s) => Some(s.clone()),
        Arg::Number(n) => Some(if n.fract() == 0.0 { (*n as i64).to_string() } else { n.to_string() }),
        Arg::Missing => None,
    }
}

/// 长度参数：纯数字或带单位（mm / inch）。
fn length_mm(args: &[Arg], i: usize) -> Option<f32> {
    match args.get(i)? {
        Arg::Number(v) => Some(*v as f32),
        Arg::Word(w) => {
            let t = w.trim();
            let end = t.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(t.len());
            let v: f32 = t[..end].trim().parse().ok()?;
            match t[end..].trim().to_ascii_uppercase().as_str() {
                "" | "MM" => Some(v),
                "INCH" | "IN" => Some(v * 25.4),
                _ => None,
            }
        }
        _ => None,
    }
}

/// 旋转角度：只接受 0 / 90 / 180 / 270。
fn rotation(args: &[Arg], i: usize) -> Option<u16> {
    match num(args, i)? as u32 {
        0 => Some(0),
        90 => Some(90),
        180 => Some(180),
        270 => Some(270),
        _ => None,
    }
}

/// 放大倍数，默认 1，最小 0.1。
fn mult(args: &[Arg], i: usize) -> f32 {
    num(args, i).filter(|v| *v > 0.0).unwrap_or(1.0).max(0.1)
}

/// 处理 `\n` 转义。
fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
}

fn pos(args: &[Arg]) -> Option<(f32, f32)> {
    Some((num(args, 0)?, num(args, 1)?))
}

// ---------------------------------------------------------------------------
// 指令处理函数
// ---------------------------------------------------------------------------

/// `SIZE w,h`：标签尺寸。
fn size(ctx: &mut ParseCtx, cmd: &RawCommand) {
    match (length_mm(&cmd.args, 0), length_mm(&cmd.args, 1)) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => {
            ctx.page.width_mm = w;
            ctx.page.height_mm = h;
            ctx.saw_size = true;
        }
        _ => ctx.error(cmd, "SIZE 参数无效，格式：SIZE 宽 mm,高 mm"),
    }
}

/// `GAP a,b` / `BLINE a,b`：标签间隙（仅用于展示）。
fn gap(ctx: &mut ParseCtx, cmd: &RawCommand) {
    if let Some(g) = length_mm(&cmd.args, 0) {
        ctx.page.gap_mm = g.max(0.0);
    }
}

/// `DIRECTION n[,mirror]`：打印方向；0 等价于整页旋转 180°。
fn direction(ctx: &mut ParseCtx, cmd: &RawCommand) {
    match num(&cmd.args, 0) {
        Some(0.0) => ctx.page.direction = 0,
        Some(1.0) => ctx.page.direction = 1,
        _ => ctx.error(cmd, "DIRECTION 参数无效，应为 0 或 1"),
    }
    if num(&cmd.args, 1) == Some(1.0) {
        ctx.warn(cmd, "DIRECTION 的镜像输出（第二参数为 1）暂不支持预览");
    }
}

/// `REFERENCE x,y`：坐标原点偏移。
fn reference(ctx: &mut ParseCtx, cmd: &RawCommand) {
    match pos(&cmd.args) {
        Some(p) => ctx.origin = p,
        None => ctx.error(cmd, "REFERENCE 参数无效，格式：REFERENCE x,y"),
    }
}

/// `SHIFT n`：垂直偏移。
fn shift(ctx: &mut ParseCtx, cmd: &RawCommand) {
    if let Some(v) = num(&cmd.args, 0) {
        ctx.page.shift_y = v;
    }
}

/// `CLS`：清空当前页。
fn cls(ctx: &mut ParseCtx, cmd: &RawCommand) {
    let n = ctx.page.elements.len();
    if n > 0 {
        ctx.info(cmd.line, format!("CLS 清除了 {} 个尚未 PRINT 的元素", n));
    }
    ctx.page.elements.clear();
}

/// `PRINT`：结束当前页。
fn print(ctx: &mut ParseCtx, _cmd: &RawCommand) {
    let finished = mem::take(&mut ctx.page);
    // 页面设置在打印机端持续有效，新页面继承
    ctx.page.width_mm = finished.width_mm;
    ctx.page.height_mm = finished.height_mm;
    ctx.page.gap_mm = finished.gap_mm;
    ctx.page.direction = finished.direction;
    ctx.page.shift_y = finished.shift_y;
    ctx.pages.push(finished);
    ctx.page_index += 1;
}

/// `TEXT x,y,"font",rotation,x_mul,y_mul,"content"[,inverse]`
fn text(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "TEXT x,y,\"font\",rotation,x_mul,y_mul,\"content\"";
    let a = &cmd.args;
    if a.len() < 7 {
        ctx.error(cmd, format!("TEXT 参数不足，格式：{}", SYNTAX));
        return;
    }
    let (Some((x, y)), Some(font), Some(rotation), Some(content)) =
        (pos(a), text_arg(a, 2), rotation(a, 3), text_arg(a, 6)) else {
        ctx.error(cmd, format!("TEXT 参数无效，格式：{}", SYNTAX));
        return;
    };
    let inverse = num(a, 7) == Some(1.0);
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation,
        kind: ElementKind::Text {
            font: FontSpec::new(font, mult(a, 4), mult(a, 5)),
            content: unescape(&content),
            inverse,
        },
    });
}

/// `BLOCK x,y,width,height,"content"[,rotation,font,x_mul,y_mul]`
fn block(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "BLOCK x,y,width,height,\"content\"[,rotation,font,x_mul,y_mul]";
    let a = &cmd.args;
    if a.len() < 5 {
        ctx.error(cmd, format!("BLOCK 参数不足，格式：{}", SYNTAX));
        return;
    }
    let (Some((x, y)), Some(w), Some(h), Some(content)) =
        (pos(a), num(a, 2), num(a, 3), text_arg(a, 4)) else {
        ctx.error(cmd, format!("BLOCK 参数无效，格式：{}", SYNTAX));
        return;
    };
    let rotation = match rotation(a, 5) {
        Some(r) if a.len() > 5 => r,
        _ => 0,
    };
    let font = match text_arg(a, 6) {
        Some(f) => FontSpec::new(f, mult(a, 7), mult(a, 8)),
        None => FontSpec::new("0", 1.0, 1.0),
    };
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation,
        kind: ElementKind::Block { width: w, height: h, font, content: unescape(&content) },
    });
}

/// `BARCODE x,y,"type",height,readable,rotation,narrow,wide,"content"`
fn barcode(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "BARCODE x,y,\"type\",height,readable,rotation,narrow,wide,\"content\"";
    let a = &cmd.args;
    if a.len() < 9 {
        ctx.error(cmd, format!("BARCODE 参数不足，格式：{}", SYNTAX));
        return;
    }
    let (Some((x, y)), Some(symbology), Some(rotation), Some(content)) =
        (pos(a), text_arg(a, 2), rotation(a, 5), text_arg(a, 8)) else {
        ctx.error(cmd, format!("BARCODE 参数无效，格式：{}", SYNTAX));
        return;
    };
    if let Err(e) = super::barcode::encode(&symbology, &content) {
        ctx.error(cmd, format!("条码 {} 无法编码：{}", symbology, e));
    }
    let narrow = num(a, 6).filter(|v| *v > 0.0).unwrap_or(2.0);
    let wide = num(a, 7).filter(|v| *v > 0.0).unwrap_or(4.0).max(narrow);
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation,
        kind: ElementKind::Barcode {
            symbology,
            height: num(a, 3).filter(|v| *v > 0.0).unwrap_or(40.0),
            readable: num(a, 4) == Some(1.0),
            narrow,
            wide,
            content,
        },
    });
}

/// `QRCODE x,y,ECC,cell_size,rotation,"content"`
fn qrcode(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "QRCODE x,y,ECC,cell_size,rotation,\"content\"";
    let a = &cmd.args;
    if a.len() < 6 {
        ctx.error(cmd, format!("QRCODE 参数不足，格式：{}", SYNTAX));
        return;
    }
    let (Some((x, y)), Some(rotation), Some(content)) = (pos(a), rotation(a, 4), text_arg(a, 5)) else {
        ctx.error(cmd, format!("QRCODE 参数无效，格式：{}", SYNTAX));
        return;
    };
    let ecc = match text_arg(a, 2).map(|s| s.to_ascii_uppercase()) {
        Some(s) if s == "L" => Some(Ecc::L),
        Some(s) if s == "M" => Some(Ecc::M),
        Some(s) if s == "Q" => Some(Ecc::Q),
        Some(s) if s == "H" => Some(Ecc::H),
        _ => None,
    };
    let Some(ecc) = ecc else {
        ctx.error(cmd, "QRCODE 的 ECC 参数无效，应为 L / M / Q / H");
        return;
    };
    if let Err(e) = super::qrcode::matrix(&content, ecc) {
        ctx.error(cmd, format!("QR 码无法生成：{}", e));
    }
    let cell_size = num(a, 3).filter(|v| *v >= 1.0).unwrap_or(4.0);
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation,
        kind: ElementKind::QrCode { ecc, cell_size, content },
    });
}

/// `LINE x1,y1,x2,y2,thickness`
fn line(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "LINE x1,y1,x2,y2,thickness";
    let a = &cmd.args;
    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(t)) =
        (num(a, 0), num(a, 1), num(a, 2), num(a, 3), num(a, 4)) else {
        ctx.error(cmd, format!("LINE 参数无效，格式：{}", SYNTAX));
        return;
    };
    ctx.push(Element {
        line: cmd.line,
        x: x1,
        y: y1,
        rotation: 0,
        kind: ElementKind::Line { x2, y2, thickness: t.max(1.0) },
    });
}

/// `BOX x,y,width,height,thickness[,radius]`
fn box_cmd(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "BOX x,y,width,height,thickness[,radius]";
    let a = &cmd.args;
    let (Some((x, y)), Some(w), Some(h), Some(t)) = (pos(a), num(a, 2), num(a, 3), num(a, 4)) else {
        ctx.error(cmd, format!("BOX 参数无效，格式：{}", SYNTAX));
        return;
    };
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation: 0,
        kind: ElementKind::Rect {
            width: w,
            height: h,
            thickness: t.max(1.0),
            filled: false,
            radius: num(a, 5).unwrap_or(0.0).max(0.0),
        },
    });
}

/// `BAR x,y,width,height`
fn bar(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "BAR x,y,width,height";
    let a = &cmd.args;
    let (Some((x, y)), Some(w), Some(h)) = (pos(a), num(a, 2), num(a, 3)) else {
        ctx.error(cmd, format!("BAR 参数无效，格式：{}", SYNTAX));
        return;
    };
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation: 0,
        kind: ElementKind::Rect { width: w, height: h, thickness: 0.0, filled: true, radius: 0.0 },
    });
}

/// `BITMAP x,y,width_bytes,height,mode,data`
fn bitmap(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "BITMAP x,y,width,height,mode,\"data\" 或逗号分隔的字节";
    let a = &cmd.args;
    let (Some((x, y)), Some(w), Some(h)) = (pos(a), num(a, 2), num(a, 3)) else {
        ctx.error(cmd, format!("BITMAP 参数无效，格式：{}", SYNTAX));
        return;
    };
    let (w, h) = (w.max(1.0) as u32, h.max(1.0) as u32);
    let needed = (w * h) as usize;
    let mut data: Vec<u8> = Vec::with_capacity(needed);
    match a.get(5) {
        Some(Arg::Str(s)) if a.len() == 6 => {
            // 十六进制字符串或原始字节
            if s.len() % 2 == 0 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                data.extend((0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0)));
            } else {
                data.extend(s.bytes().map(|b| b));
            }
        }
        _ => {
            for arg in &a[5..] {
                match arg.as_f64() {
                    Some(v) => data.push(v as i64 as u8),
                    None => break,
                }
            }
        }
    }
    if data.len() < needed {
        ctx.warn(cmd, format!("BITMAP 数据不足（需要 {} 字节，实际 {}），已用 0 填充", needed, data.len()));
        data.resize(needed, 0);
    }
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation: 0,
        kind: ElementKind::Bitmap { width_bytes: w, height: h, data },
    });
}

/// `PUTBMP x,y,"file"[,bpp]`：优先使用 `DOWNLOAD` 的文件，其次查找本地文件。
fn putbmp(ctx: &mut ParseCtx, cmd: &RawCommand) {
    const SYNTAX: &str = "PUTBMP x,y,\"file.bmp\"";
    let a = &cmd.args;
    let (Some((x, y)), Some(name)) = (pos(a), text_arg(a, 2)) else {
        ctx.error(cmd, format!("PUTBMP 参数无效，格式：{}", SYNTAX));
        return;
    };
    let mut data = ctx.drive.get(&name.to_ascii_uppercase()).cloned();
    if data.is_none() {
        if let Some(dir) = &ctx.base_dir {
            let path = dir.join(&name);
            match std::fs::read(&path) {
                Ok(bytes) => data = Some(bytes),
                Err(_) => ctx.warn(cmd, format!("找不到图片文件 \"{}\"（已查找 {}）", name, path.display())),
            }
        } else {
            ctx.warn(cmd, format!("找不到图片文件 \"{}\"，请先保存 TSPL 文件或使用 DOWNLOAD", name));
        }
    }
    let size = data.as_deref().and_then(bmp_size);
    ctx.push(Element {
        line: cmd.line,
        x,
        y,
        rotation: 0,
        kind: ElementKind::Image { name, size, data },
    });
}

/// `DOWNLOAD "file",size,<bytes…>`：保存到内存盘，供 `PUTBMP` 使用。
fn download(ctx: &mut ParseCtx, cmd: &RawCommand) {
    let Some(name) = text_arg(&cmd.args, 0) else {
        ctx.warn(cmd, "DOWNLOAD 缺少文件名，已忽略");
        return;
    };
    if cmd.payload.is_empty() {
        ctx.warn(cmd, format!("DOWNLOAD \"{}\" 未包含数据", name));
        return;
    }
    ctx.drive.insert(name.to_ascii_uppercase(), cmd.payload.clone());
}

/// 从 BMP 文件头读取像素尺寸。
fn bmp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 26 || &bytes[0..2] != b"BM" {
        return None;
    }
    let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
    let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    Some((w.unsigned_abs(), h.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_typical_label() {
        let src = r#"
            SIZE 40 mm, 30 mm
            GAP 2 mm, 0 mm
            CLS
            TEXT 20,10,"TSS24.BF2",0,1,1,"Hello 中文"
            BARCODE 20,50,"128",60,1,0,2,4,"ABC123"
            QRCODE 250,40,M,4,0,"https://example.com"
            BOX 10,5,300,200,2
            LINE 10,100,310,100,1
            BAR 10,120,50,20
            PRINT 1
        "#;
        let r = parse(src);
        assert!(r.diagnostics.iter().all(|d| d.severity != Severity::Error), "{:?}", r.diagnostics);
        let pages = &r.doc.pages;
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].width_mm, 40.0);
        assert_eq!(pages[0].elements.len(), 6);
        let text = &pages[0].elements[0];
        assert_eq!(text.line, 5);
        assert_eq!(text.x, 20.0);
        assert_eq!(text.rotation, 0);
    }

    #[test]
    fn multiple_pages_are_split_by_print() {
        let src = "CLS\nTEXT 10,10,\"3\",0,1,1,\"A\"\nPRINT 1\nCLS\nTEXT 10,10,\"3\",0,1,1,\"B\"\nPRINT 1\nCLS\n";
        let r = parse(src);
        assert_eq!(r.doc.pages.len(), 2);
        assert_eq!(r.doc.pages[1].elements[0].x, 10.0);
    }

    #[test]
    fn direction_and_reference_are_applied() {
        let src = "DIRECTION 0\nREFERENCE 10,20\nCLS\nTEXT 10,10,\"3\",0,1,1,\"A\"\n";
        let r = parse(src);
        let el = &r.doc.pages[0].elements[0];
        assert_eq!((el.x, el.y), (20.0, 30.0));
        assert_eq!(r.doc.pages[0].direction, 0);
    }

    #[test]
    fn invalid_rotation_reports_error() {
        let r = parse("TEXT 10,10,\"3\",45,1,1,\"A\"");
        assert!(r.diagnostics.iter().any(|d| d.severity == Severity::Error));
        assert!(r.doc.pages[0].elements.is_empty());
    }

    #[test]
    fn unknown_command_warns_but_keeps_parsing() {
        let r = parse("FOO 1\nTEXT 10,10,\"3\",0,1,1,\"A\"\n");
        assert_eq!(r.diagnostics[0].severity, Severity::Warning);
        assert_eq!(r.doc.pages[0].elements.len(), 1);
    }

    #[test]
    fn bitmap_accepts_bytes_and_hex() {
        let a = parse("BITMAP 0,0,1,2,0,255,0");
        match &a.doc.pages[0].elements[0].kind {
            ElementKind::Bitmap { data, .. } => assert_eq!(data, &vec![255, 0]),
            _ => panic!(),
        }
        let b = parse("BITMAP 0,0,1,2,0,\"FF00\"");
        match &b.doc.pages[0].elements[0].kind {
            ElementKind::Bitmap { data, .. } => assert_eq!(data, &vec![255, 0]),
            _ => panic!(),
        }
    }

    #[test]
    fn download_then_putbmp_resolves_image() {
        let mut bmp = vec![b'B', b'M'];
        bmp.extend_from_slice(&[0; 16]);
        bmp.extend_from_slice(&4i32.to_le_bytes()); // width
        bmp.extend_from_slice(&2i32.to_le_bytes()); // height
        let nums: Vec<String> = bmp.iter().map(|b| b.to_string()).collect();
        let src = format!("DOWNLOAD \"X.BMP\",{}\n{}\nEOP\nPUTBMP 10,10,\"x.bmp\"\n", bmp.len(), nums.join(","));
        let r = parse(&src);
        assert!(r.diagnostics.iter().all(|d| d.severity == Severity::Info), "{:?}", r.diagnostics);
        match &r.doc.pages[0].elements[0].kind {
            ElementKind::Image { size, data, .. } => {
                assert_eq!(*size, Some((4, 2)));
                assert_eq!(data.as_ref().map(|d| d.len()), Some(bmp.len()));
            }
            _ => panic!(),
        }
    }

    #[test]
    fn text_unescapes_newline() {
        let r = parse("TEXT 0,0,\"3\",0,1,1,\"a\\nb\"");
        match &r.doc.pages[0].elements[0].kind {
            ElementKind::Text { content, .. } => assert_eq!(content, "a\nb"),
            _ => panic!(),
        }
    }
}
