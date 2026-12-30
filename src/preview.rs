//! 预览渲染：把 [`Page`] 绘制到 egui 画布。
//!
//! 坐标约定：TSPL 坐标以"点"为单位。每个元素先在自身的局部坐标系中生成图形，
//! 再经 [`ElXf`]（锚点 + 元素旋转）与 [`Canvas`]（页面 → 屏幕，含 `DIRECTION 0` 的 180° 翻转、
//! `SHIFT` 偏移与缩放）变换到屏幕。

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{Mesh, Vertex};
use egui::text::{ByteIndex, Galley, LayoutJob, LayoutSection, TextFormat};
use egui::{
    Color32, ColorImage, FontFamily, FontId, Painter, Pos2, Response, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2,
};

use crate::tspl::barcode;
use crate::tspl::model::{dots_per_mm, is_wide_char, rotate, Ecc, Element, ElementKind, FontSpec, Page};
use crate::tspl::qrcode;

/// 自定义字体族名，见 `app::setup_fonts`。
pub const FAMILY_CJK: &str = "tspl_cjk";
pub const FAMILY_MONO: &str = "tspl_mono";
pub const FAMILY_TTF: &str = "tspl_ttf";

const INK: Color32 = Color32::BLACK;
const PAPER: Color32 = Color32::WHITE;
const ERROR: Color32 = Color32::from_rgb(220, 50, 50);
const HIGHLIGHT: Color32 = Color32::from_rgb(0, 120, 255);

/// 缩放模式。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Zoom {
    /// 适应窗口
    #[default]
    Fit,
    /// 每点对应的屏幕像素数
    Scale(f32),
}

/// 鼠标悬停的元素信息。
#[derive(Debug, Clone)]
pub struct HoverInfo {
    pub index: usize,
    pub line: usize,
    pub description: String,
    /// 页面坐标包围盒（点）
    pub bounds: (f32, f32, f32, f32),
}

/// 跨帧保留的预览状态。
#[derive(Default)]
pub struct PreviewState {
    pub zoom: Zoom,
    pub pan: Vec2,
    textures: HashMap<String, TextureHandle>,
    qr_cache: HashMap<(String, Ecc), Arc<Vec<Vec<bool>>>>,
    pub hover: Option<HoverInfo>,
}

impl PreviewState {
    /// 清空纹理与二维码缓存（文档重新解析后调用）。
    pub fn clear_caches(&mut self) {
        self.textures.clear();
        self.qr_cache.clear();
    }
}

/// 页面坐标 → 屏幕坐标。
struct Canvas {
    scale: f32,
    /// 页面 (0,0) 的屏幕坐标
    origin: Pos2,
    page_w: f32,
    page_h: f32,
    /// `DIRECTION 0`：整页旋转 180°
    flip: bool,
    /// `SHIFT` 垂直偏移（点）
    shift_y: f32,
}

impl Canvas {
    /// 页面坐标（不含 SHIFT）→ 屏幕。
    fn page_pt(&self, x: f32, y: f32) -> Pos2 {
        let y = y + self.shift_y;
        let (x, y) = if self.flip {
            (self.page_w - x, self.page_h - y)
        } else {
            (x, y)
        };
        self.origin + Vec2::new(x, y) * self.scale
    }

    /// 屏幕 → 页面坐标（不含 SHIFT）。
    fn to_dots(&self, p: Pos2) -> (f32, f32) {
        let d = (p - self.origin) / self.scale;
        let (x, y) = if self.flip {
            (self.page_w - d.x, self.page_h - d.y)
        } else {
            (d.x, d.y)
        };
        (x, y - self.shift_y)
    }

    /// 使页面坐标 `pt` 落在屏幕坐标 `target` 上所需的 origin。
    fn origin_for(&self, pt: (f32, f32), target: Pos2) -> Pos2 {
        let probe = Canvas { origin: Pos2::ZERO, ..*self };
        let s = probe.page_pt(pt.0, pt.1);
        target - s.to_vec2()
    }

    fn paper_rect(&self) -> egui::Rect {
        let a = self.page_pt(0.0, 0.0);
        let b = self.page_pt(self.page_w, self.page_h);
        // 页面翻转（DIRECTION 0）时 a/b 的 min/max 会互换，这里统一归正。
        egui::Rect::from_min_max(a.min(b), a.max(b))
    }
}

/// 元素局部坐标 → 屏幕（锚点 + 旋转）。
struct ElXf<'a> {
    canvas: &'a Canvas,
    /// 锚点的屏幕坐标
    origin: Pos2,
    /// 局部 u 方向每 1 点对应的屏幕向量
    ux: Vec2,
    /// 局部 v 方向每 1 点对应的屏幕向量
    uy: Vec2,
}

impl<'a> ElXf<'a> {
    fn new(canvas: &'a Canvas, el: &'a Element) -> Self {
        let origin = canvas.page_pt(el.x, el.y);
        let ex = canvas.page_pt(el.x + 1.0, el.y) - origin;
        let ey = canvas.page_pt(el.x, el.y + 1.0) - origin;
        let (rx, ry) = rotate(1.0, 0.0, el.rotation);
        let (sx, sy) = rotate(0.0, 1.0, el.rotation);
        Self {
            canvas,
            origin,
            ux: ex * rx + ey * ry,
            uy: ex * sx + ey * sy,
        }
    }

    fn pt(&self, u: f32, v: f32) -> Pos2 {
        self.origin + self.ux * u + self.uy * v
    }

    fn rect(&self, u: f32, v: f32, w: f32, h: f32) -> egui::Rect {
        let a = self.pt(u, v);
        let b = self.pt(u + w, v + h);
        egui::Rect::from_min_max(a.min(b), a.max(b))
    }
}

// ---------------------------------------------------------------------------
// 公共入口
// ---------------------------------------------------------------------------

/// 绘制一页，返回画布的响应区域。
pub fn show(ui: &mut Ui, page: &Page, dpi: u16, st: &mut PreviewState) -> Response {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let painter = ui.painter_at(rect);
    let bg = ui.visuals().extreme_bg_color;
    painter.rect_filled(rect, 0.0, bg);

    let dpm = dots_per_mm(dpi);
    let page_w = page.width_mm * dpm;
    let page_h = page.height_mm * dpm;
    let pad = 24.0;
    let fit = f32::min(
        (rect.width() - pad * 2.0).max(1.0) / page_w.max(1.0),
        (rect.height() - pad * 2.0).max(1.0) / page_h.max(1.0),
    );
    let centered = |scale: f32| rect.min + (rect.size() - Vec2::new(page_w, page_h) * scale) / 2.0;

    if matches!(st.zoom, Zoom::Fit) {
        st.pan = Vec2::ZERO;
    }
    let scale = match st.zoom {
        Zoom::Fit => fit,
        Zoom::Scale(s) => s,
    };
    let mut canvas = Canvas {
        scale,
        origin: centered(scale) + st.pan,
        page_w,
        page_h,
        flip: page.direction == 0,
        shift_y: page.shift_y,
    };

    // 滚轮缩放：保持鼠标下的点不动
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if resp.hovered() && scroll != 0.0 {
        if let Some(mouse) = resp.hover_pos() {
            let under = canvas.to_dots(mouse);
            let next = (scale * 1.1f32.powf(scroll / 120.0)).clamp(fit * 0.25, 64.0);
            canvas.scale = next;
            let origin = canvas.origin_for(under, mouse);
            st.zoom = Zoom::Scale(next);
            st.pan = origin - centered(next);
        }
    }
    // 拖动平移
    if resp.dragged() {
        if matches!(st.zoom, Zoom::Fit) {
            st.zoom = Zoom::Scale(scale);
        }
        st.pan += resp.drag_delta();
        canvas.origin = centered(scale) + st.pan;
    }
    // 双击复位
    if resp.double_clicked() {
        st.zoom = Zoom::Fit;
        st.pan = Vec2::ZERO;
        canvas.origin = centered(fit);
        canvas.scale = fit;
    }

    // 纸张与间隙
    let paper = canvas.paper_rect();
    painter.rect_filled(paper.translate(vec2(4.0, 6.0)), 3.0, bg.gamma_multiply(0.5));
    painter.rect_filled(paper, 3.0, PAPER);
    if page.gap_mm > 0.0 {
        let gap = egui::Rect::from_min_max(
            pos2(paper.left(), paper.bottom()),
            pos2(paper.right(), paper.bottom() + page.gap_mm * dpm * canvas.scale),
        );
        painter.rect_filled(gap, 0.0, bg.gamma_multiply(0.7));
    }

    // 元素（裁剪到纸张范围）
    let content_painter = painter.with_clip_rect(paper.intersect(rect));
    for el in &page.elements {
        let xf = ElXf::new(&canvas, el);
        draw_element(ui, &content_painter, &canvas, &xf, el, st);
    }

    // 悬停高亮
    st.hover = None;
    if resp.hovered() {
        if let Some(p) = resp.hover_pos() {
            let (dx, dy) = canvas.to_dots(p);
            for (i, el) in page.elements.iter().enumerate().rev() {
                let b @ (x0, y0, x1, y1) = el.bounds();
                if dx >= x0 && dx <= x1 && dy >= y0 && dy <= y1 {
                    let a = canvas.page_pt(x0, y0);
                    let c = canvas.page_pt(x1, y1);
                    painter.rect_stroke(
                        egui::Rect::from_min_max(a.min(c), a.max(c)),
                        0.0,
                        Stroke::new(1.5, HIGHLIGHT),
                        StrokeKind::Outside,
                    );
                    st.hover = Some(HoverInfo {
                        index: i,
                        line: el.line,
                        description: el.describe(),
                        bounds: b,
                    });
                    break;
                }
            }
        }
    }

    // 页面信息
    let info = format!(
        "{:.1} × {:.1} mm  ·  {} × {} dots @ {} dpi  ·  {} 个元素",
        page.width_mm,
        page.height_mm,
        page_w as u32,
        page_h as u32,
        dpi,
        page.elements.len()
    );
    painter.text(
        rect.left_bottom() + vec2(12.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        info,
        FontId::proportional(12.0),
        ui.visuals().text_color(),
    );
    resp
}

// ---------------------------------------------------------------------------
// 元素绘制
// ---------------------------------------------------------------------------

fn draw_element(ui: &mut Ui, painter: &Painter, canvas: &Canvas, xf: &ElXf, el: &Element, st: &mut PreviewState) {
    match &el.kind {
        ElementKind::Text { font, content, inverse } => {
            let (w, h) = el.local_size();
            if *inverse {
                quad(painter, xf, 0.0, 0.0, w, h, INK);
            }
            draw_text(painter, xf, font, content, if *inverse { PAPER } else { INK }, 0.0, 0.0);
        }
        ElementKind::Block { width, height, font, content } => {
            let lines = wrap_text(content, font, *width);
            // 矩形放不下的行不绘制（与打印机一致：超出部分被截断）。
            let line_h = font.metrics().height * font.y_mul;
            let max_lines = if line_h > 0.0 { (*height / line_h).floor().max(1.0) as usize } else { lines.len() };
            let joined = lines.iter().take(max_lines).cloned().collect::<Vec<_>>().join("\n");
            draw_text(painter, xf, font, &joined, INK, 0.0, 0.0);
        }
        ElementKind::Barcode { symbology, height, readable, narrow, wide, content } => {
            match barcode::encode(symbology, content) {
                Ok(p) => {
                    for (x, w) in p.bars_dots(*narrow, *wide) {
                        quad(painter, xf, x, 0.0, w, *height, INK);
                    }
                    if *readable {
                        let font = FontSpec::new("2", 1.0, 1.0);
                        for (text, cx) in p.text_dots(*narrow, *wide) {
                            let w = text_width(&text, &font);
                            draw_text(painter, xf, &font, &text, INK, cx - w / 2.0, *height);
                        }
                    }
                }
                Err(_) => placeholder(painter, xf, 120.0 * narrow.max(1.0), height.max(20.0), "条码无法编码"),
            }
        }
        ElementKind::QrCode { ecc, cell_size, content } => {
            if let Some(m) = qr_matrix(st, content, *ecc) {
                let cs = *cell_size;
                for (y, row) in m.iter().enumerate() {
                    for (x, &dark) in row.iter().enumerate() {
                        if dark {
                            quad(painter, xf, x as f32 * cs, y as f32 * cs, cs, cs, INK);
                        }
                    }
                }
            } else {
                placeholder(painter, xf, 80.0, 80.0, "QR 无法生成");
            }
        }
        ElementKind::Line { x2, y2, thickness } => {
            // 局部坐标：起点为原点，终点相对锚点
            thick_line(painter, xf, 0.0, 0.0, x2 - el.x, y2 - el.y, *thickness, INK);
        }
        ElementKind::Rect { width, height, thickness, filled, radius } => {
            if *filled {
                quad(painter, xf, 0.0, 0.0, *width, *height, INK);
            } else if *radius > 0.0 {
                let pts = rounded_rect_points(*width, *height, *radius);
                let screen: Vec<Pos2> = pts.iter().map(|(x, y)| xf.pt(*x, *y)).collect();
                painter.add(Shape::closed_line(screen, Stroke::new(thickness.max(1.0) * canvas.scale, INK)));
            } else {
                let (w, h, t) = (*width, *height, thickness.max(1.0));
                quad(painter, xf, 0.0, 0.0, w, t, INK);
                quad(painter, xf, 0.0, h - t, w, t, INK);
                quad(painter, xf, 0.0, t, t, h - 2.0 * t, INK);
                quad(painter, xf, w - t, t, t, h - 2.0 * t, INK);
            }
        }
        ElementKind::Bitmap { width_bytes, height, data } => {
            let (w, h) = (*width_bytes * 8, *height);
            let key = format!("bitmap:{:x}", fnv(data));
            let id = texture(st, ui, &key, move || {
                let mut gray = Vec::with_capacity((w * h) as usize);
                for y in 0..h {
                    for xb in 0..*width_bytes {
                        let byte = data[(y * width_bytes + xb) as usize];
                        for bit in (0..8).rev() {
                            gray.push(if byte >> bit & 1 == 1 { 0 } else { 255 });
                        }
                    }
                }
                ColorImage::from_gray([w as usize, h as usize], &gray)
            });
            image_quad(painter, xf, id, w as f32, h as f32);
        }
        ElementKind::Image { name, size, data } => match data {
            Some(bytes) => {
                let key = format!("image:{}:{:x}", name, fnv(bytes));
                let (dw, dh) = size.unwrap_or((1, 1));
                let id = texture(st, ui, &key, || match decode_image(bytes) {
                    Some(img) => img,
                    None => ColorImage::new([1, 1], vec![PAPER]),
                });
                image_quad(painter, xf, id, dw as f32, dh as f32);
            }
            None => placeholder(painter, xf, size.map(|(w, _)| w as f32).unwrap_or(80.0), size.map(|(_, h)| h as f32).unwrap_or(60.0), name),
        },
    }
}

fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}

fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// 填充局部矩形。
fn quad(painter: &Painter, xf: &ElXf, x: f32, y: f32, w: f32, h: f32, color: Color32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let pts = vec![
        xf.pt(x, y),
        xf.pt(x + w, y),
        xf.pt(x + w, y + h),
        xf.pt(x, y + h),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// 任意角度的粗线段。
fn thick_line(painter: &Painter, xf: &ElXf, x1: f32, y1: f32, x2: f32, y2: f32, t: f32, color: Color32) {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 {
        quad(painter, xf, x1 - t / 2.0, y1 - t / 2.0, t, t, color);
        return;
    }
    let (nx, ny) = (-dy / len * t / 2.0, dx / len * t / 2.0);
    let pts = vec![
        xf.pt(x1 + nx, y1 + ny),
        xf.pt(x2 + nx, y2 + ny),
        xf.pt(x2 - nx, y2 - ny),
        xf.pt(x1 - nx, y1 - ny),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// 无法渲染的元素占位框。
fn placeholder(painter: &Painter, xf: &ElXf, w: f32, h: f32, label: &str) {
    let r = xf.rect(0.0, 0.0, w, h);
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, ERROR), StrokeKind::Middle);
    painter.text(
        pos2(r.left(), r.top()) - vec2(0.0, 2.0),
        egui::Align2::LEFT_BOTTOM,
        format!("⚠ {}", label),
        FontId::proportional(11.0),
        ERROR,
    );
}

// ---------------------------------------------------------------------------
// 文本
// ---------------------------------------------------------------------------

fn family_for(font_name: &str) -> FontFamily {
    let upper = font_name.trim().to_ascii_uppercase();
    let fam = if (1..=8).any(|n| upper == n.to_string()) {
        FAMILY_MONO
    } else if upper.contains("TTF") {
        FAMILY_TTF
    } else {
        FAMILY_CJK
    };
    FontFamily::Name(fam.into())
}

fn text_job(text: &str, font_id: FontId, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.text = text.to_string();
    job.wrap.max_width = f32::INFINITY;
    job.sections.push(LayoutSection {
        leading_space: 0.0,
        wrap_indent: 0.0,
        byte_range: ByteIndex(0)..ByteIndex(job.text.len()),
        format: TextFormat { font_id, color, ..Default::default() },
    });
    job
}

/// 等宽字体的文本宽度（点）。
fn text_width(text: &str, font: &FontSpec) -> f32 {
    let m = font.metrics();
    text.chars()
        .map(|c| if is_wide_char(c) { m.cjk_w } else { m.ascii_w } * font.x_mul)
        .sum()
}

/// 按字符宽度把文本换行到 `max_w` 内。
fn wrap_text(text: &str, font: &FontSpec, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0.0;
        let mut last_space: Option<usize> = None;
        for c in para.chars() {
            let w = if is_wide_char(c) { font.metrics().cjk_w } else { font.metrics().ascii_w } * font.x_mul;
            if cur_w + w > max_w && !cur.is_empty() {
                // 西文单词在空格处断开，CJK 可在任意位置断开
                if let Some(sp) = last_space.filter(|&sp| sp > 0 && c.is_ascii_alphanumeric()) {
                    let tail = cur[sp..].to_string();
                    lines.push(cur[..sp].trim_end().to_string());
                    cur = tail;
                    cur_w = text_width(&cur, font);
                } else {
                    lines.push(std::mem::take(&mut cur));
                    cur_w = 0.0;
                }
                last_space = None;
            }
            cur_w += w;
            cur.push(c);
            if c == ' ' {
                last_space = Some(cur.len());
            }
        }
        lines.push(cur);
    }
    lines
}

/// 把排版好的文本网格缩放后放置到局部坐标 `(u, v)`。
#[allow(clippy::too_many_arguments)]
fn emit_text(painter: &Painter, xf: &ElXf, galley: &Galley, u: f32, v: f32, sx: f32, dx: f32, dy: f32) {
    if galley.rows.is_empty() {
        return;
    }
    // 字形网格的 UV 是字体图集的像素坐标，绘制前需按图集尺寸归一化，
    // 否则采样落在图集之外，文字会完全透明。
    let tex = painter.fonts(|f| f.font_image_resolution());
    let uv_norm = vec2(
        1.0 / tex[0].max(1) as f32,
        1.0 / tex[1].max(1) as f32,
    );
    let scale = xf.canvas.scale;
    let ux = xf.ux / scale;
    let uy = xf.uy / scale;
    let origin = xf.pt(u, v);
    let mut mesh = Mesh::with_texture(galley.rows[0].row.visuals.mesh.texture_id);
    for row in &galley.rows {
        let rm = &row.row.visuals.mesh;
        let base = mesh.vertices.len() as u32;
        for vtx in &rm.vertices {
            let x = vtx.pos.x + row.pos.x + dx;
            let y = vtx.pos.y + row.pos.y + dy;
            mesh.vertices.push(Vertex {
                pos: origin + ux * (x * sx) + uy * y,
                uv: pos2(vtx.uv.x * uv_norm.x, vtx.uv.y * uv_norm.y),
                ..*vtx
            });
        }
        for i in &rm.indices {
            mesh.indices.push(base + i);
        }
    }
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

/// 在局部坐标 `(u0, v0)` 处绘制文本（按 TSPL 字体度量逐字排版）。
fn draw_text(
    painter: &Painter,
    xf: &ElXf,
    font: &FontSpec,
    text: &str,
    color: Color32,
    u0: f32,
    v0: f32,
) {
    let m = font.metrics();
    let scale = xf.canvas.scale;
    let line_h = m.height * font.y_mul;
    let font_id = FontId::new((line_h * scale).max(1.0), family_for(&font.name));

    for (li, line) in text.split('\n').enumerate() {
        let v = v0 + li as f32 * line_h;
        if m.proportional {
            let galley = painter.fonts_mut(|f| f.layout_job(text_job(line, font_id.clone(), color)));
            emit_text(painter, xf, &galley, u0, v, font.x_mul / font.y_mul, 0.0, 0.0);
        } else {
            let mut u = u0;
            for c in line.chars() {
                let cw = if is_wide_char(c) { m.cjk_w } else { m.ascii_w } * font.x_mul;
                let galley = painter.fonts_mut(|f| f.layout_job(text_job(&c.to_string(), font_id.clone(), color)));
                let gw = galley.rect.width().max(0.5);
                // 水平：按格宽等比缩放；垂直：在行高内居中
                let sx = (cw * scale / gw).min(3.0);
                let dx = -galley.rect.min.x * sx;
                let dy = (line_h * scale - galley.rect.height()) / 2.0 - galley.rect.min.y;
                emit_text(painter, xf, &galley, u, v, sx, dx, dy);
                u += cw;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 图片
// ---------------------------------------------------------------------------

fn qr_matrix(st: &mut PreviewState, content: &str, ecc: Ecc) -> Option<Arc<Vec<Vec<bool>>>> {
    let key = (content.to_string(), ecc);
    if let Some(m) = st.qr_cache.get(&key) {
        return Some(m.clone());
    }
    match qrcode::matrix(content, ecc) {
        Ok(m) => {
            let m = Arc::new(m);
            st.qr_cache.insert(key, m.clone());
            Some(m)
        }
        Err(_) => None,
    }
}

fn decode_image(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    Some(ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()))
}

fn texture(st: &mut PreviewState, ui: &Ui, key: &str, load: impl FnOnce() -> ColorImage) -> TextureId {
    if let Some(t) = st.textures.get(key) {
        return t.id();
    }
    let handle = ui.ctx().load_texture(key.to_string(), load(), TextureOptions::NEAREST);
    let id = handle.id();
    st.textures.insert(key.to_string(), handle);
    id
}

/// 以纹理四边形绘制图片（支持任意旋转/翻转）。
fn image_quad(painter: &Painter, xf: &ElXf, id: TextureId, w: f32, h: f32) {
    let v = |p: Pos2, uv: (f32, f32)| Vertex { pos: p, uv: pos2(uv.0, uv.1), color: Color32::WHITE };
    let mut mesh = Mesh::with_texture(id);
    mesh.vertices = vec![
        v(xf.pt(0.0, 0.0), (0.0, 0.0)),
        v(xf.pt(w, 0.0), (1.0, 0.0)),
        v(xf.pt(w, h), (1.0, 1.0)),
        v(xf.pt(0.0, h), (0.0, 1.0)),
    ];
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::Mesh(Arc::new(mesh)));
}

fn rounded_rect_points(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let steps = 6;
    let mut pts = Vec::new();
    let corners = [
        (w - r, r, -90.0f32),
        (w - r, h - r, 0.0),
        (r, h - r, 90.0),
        (r, r, 180.0),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=steps {
            let a = (start + 90.0 * i as f32 / steps as f32).to_radians();
            pts.push((cx + a.cos() * r, cy + a.sin() * r));
        }
    }
    pts
}

/// FNV-1a 哈希，用作缓存键。
fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_at_width() {
        let font = FontSpec::new("TSS24.BF2", 1.0, 1.0);
        let lines = wrap_text("HELLO WORLD FOO", &font, 100.0);
        assert_eq!(lines, vec!["HELLO", "WORLD", "FOO"]);
        let lines = wrap_text("中文标签测试文本", &font, 4.0 * 24.0);
        assert_eq!(lines, vec!["中文标签", "测试文本"]);
    }

    #[test]
    fn text_width_uses_half_width_ascii() {
        let font = FontSpec::new("TSS24.BF2", 1.0, 1.0);
        assert_eq!(text_width("AB中", &font), 12.0 + 12.0 + 24.0);
    }
}
