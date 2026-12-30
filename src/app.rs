//! 桌面应用：工具栏 + TSPL 编辑器 + 实时预览 + 诊断面板。
//!
//! 编辑器内容变化后延迟 200ms 重新解析（[`REPARSE_DELAY`]），解析结果驱动预览与诊断列表。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    scroll_area::ScrollArea, Color32, FontData, FontDefinitions, FontFamily, Key, KeyboardShortcut,
    Modifiers, RichText, TextStyle, TextEdit, ViewportBuilder, ViewportCommand,
};
use crate::preview::{self, PreviewState, Zoom};
use crate::tspl::{parse_with, ParseResult, Severity};

/// 内置示例。
pub const EXAMPLES: &[(&str, &str)] = &[
    ("基础标签", include_str!("../examples/basic.tspl")),
    ("多页 / DIRECTION", include_str!("../examples/multi_page.tspl")),
    ("条码与二维码", include_str!("../examples/barcode_gallery.tspl")),
    ("位图 / 文本块 / 图片", include_str!("../examples/bitmap_and_image.tspl")),
    ("错误示例", include_str!("../examples/errors.tspl")),
];

const OPEN_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::O);
const SAVE_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::S);
const REPARSE_DELAY: Duration = Duration::from_millis(200);
const STATUS_TTL: Duration = Duration::from_secs(4);

/// 应用状态。
pub struct TsplApp {
    source: String,
    path: Option<PathBuf>,
    parsed: ParseResult,
    /// 源码最后一次变化的时间，用于延迟解析
    dirty_since: Option<Instant>,
    dpi: u16,
    page_index: usize,
    preview: PreviewState,
    /// 临时状态提示 (时间, 文本, 是否错误)
    status: Option<(Instant, String, bool)>,
}

/// 启动应用。
pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("TSPL 标签预览"),
        ..Default::default()
    };
    eframe::run_native(
        "TSPL 标签预览",
        options,
        Box::new(|cc| Ok(Box::new(TsplApp::new(cc)))),
    )
}

impl TsplApp {
    /// 创建应用实例并安装字体。
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let font_warning = setup_fonts(&cc.egui_ctx);
        let mut app = Self::with_source(EXAMPLES[0].1);
        if let Some(w) = font_warning {
            app.set_status(w, true);
        }
        app
    }

    /// 以给定源码创建应用实例（不安装字体，供测试与快照工具使用）。
    pub fn with_source(source: &str) -> Self {
        let mut app = Self {
            source: source.to_string(),
            path: None,
            parsed: ParseResult::default(),
            dirty_since: None,
            dpi: 203,
            page_index: 0,
            preview: PreviewState::default(),
            status: None,
        };
        app.reparse();
        app
    }

    /// 替换编辑器内容并立即重新解析。
    pub fn load_source(&mut self, source: &str) {
        self.source = source.to_string();
        self.path = None;
        self.page_index = 0;
        self.dirty_since = None;
        self.reparse();
    }

    /// 设置打印头分辨率。
    pub fn set_dpi(&mut self, dpi: u16) {
        self.dpi = dpi;
    }

    /// 文档页数。
    pub fn pages(&self) -> usize {
        self.parsed.doc.pages.len()
    }

    /// 设置显示的页码（从 0 开始）。
    pub fn set_page(&mut self, index: usize) {
        self.page_index = index;
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = Some((Instant::now(), msg.into(), is_error));
    }

    fn reparse(&mut self) {
        let base_dir = self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        self.parsed = parse_with(&self.source, base_dir.as_deref());
        let n = self.parsed.doc.pages.len();
        if self.page_index >= n {
            self.page_index = n.saturating_sub(1);
        }
        self.preview.clear_caches();
    }

    // ---- 文件操作 ----

    fn open_file(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("TSPL 文件", &["tspl", "txt", "prn"]);
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(handle) = dialog.pick_file() else { return };
        let path = handle;
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.source = text;
                self.path = Some(path.clone());
                self.page_index = 0;
                self.reparse();
                self.dirty_since = None;
                self.set_status(format!("已打开 {}", path.display()), false);
            }
            Err(e) => self.set_status(format!("无法读取 {}：{}", path.display(), e), true),
        }
    }

    fn save_file(&mut self) {
        if self.path.is_none() {
            self.save_file_as();
            return;
        }
        self.write_to(self.path.clone().unwrap());
    }

    fn save_file_as(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("TSPL 文件", &["tspl"])
            .set_file_name("label.tspl");
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(handle) = dialog.save_file() {
            let path = handle;
            self.write_to(path);
        }
    }

    fn write_to(&mut self, path: PathBuf) {
        match std::fs::write(&path, &self.source) {
            Ok(()) => {
                self.set_status(format!("已保存 {}", path.display()), false);
                if self.path.as_deref() != Some(path.as_path()) {
                    self.path = Some(path);
                    self.reparse();
                }
            }
            Err(e) => self.set_status(format!("保存失败 {}：{}", path.display(), e), true),
        }
    }

    // ---- 键盘 ----

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_shortcut(&OPEN_SHORTCUT)) {
            self.open_file();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SAVE_SHORTCUT)) {
            self.save_file();
        }
    }

    // ---- 面板 ----

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(true, |ui| {
                if ui.button("打开 (Ctrl+O)").clicked() {
                    self.open_file();
                }
                if ui.button("保存 (Ctrl+S)").clicked() {
                    self.save_file();
                }
                if ui.button("另存为…").clicked() {
                    self.save_file_as();
                }
            });
            ui.separator();
            ui.label("示例");
            let current = EXAMPLES
                .iter()
                .find(|(_, src)| *src == self.source)
                .map(|(n, _)| *n)
                .unwrap_or("选择…");
            egui::ComboBox::from_id_salt("examples")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (name, src) in EXAMPLES {
                        if ui.selectable_label(*src == self.source, *name).clicked() {
                            self.source = src.to_string();
                            self.path = None;
                            self.page_index = 0;
                            self.dirty_since = Some(Instant::now());
                        }
                    }
                });
            ui.separator();
            ui.label("打印头分辨率");
            egui::ComboBox::from_id_salt("dpi")
                .selected_text(format!("{} dpi", self.dpi))
                .show_ui(ui, |ui| {
                    for dpi in [203u16, 300, 600] {
                        ui.selectable_value(&mut self.dpi, dpi, format!("{} dpi", dpi));
                    }
                });
            ui.separator();
            let counts = self.counts();
            ui.label(
                RichText::new(format!("● {}", counts.0))
                    .color(Color32::from_rgb(235, 90, 90))
                    .strong(),
            )
            .on_hover_text("错误：无法解析或无法渲染");
            ui.label(
                RichText::new(format!("● {}", counts.1))
                    .color(Color32::from_rgb(235, 180, 60))
                    .strong(),
            )
            .on_hover_text("警告：已跳过或近似处理");
            if let Some((t, msg, is_error)) = &self.status {
                if t.elapsed() < STATUS_TTL {
                    ui.separator();
                    let color = if *is_error { Color32::from_rgb(235, 90, 90) } else { ui.visuals().text_color() };
                    ui.label(RichText::new(msg).color(color));
                } else {
                    self.status = None;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &self.path {
                    Some(p) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        ui.label(RichText::new(name).monospace().weak())
                    }
                    None => ui.label(RichText::new("未保存（示例）").weak()),
                }
            });
        });
    }

    fn counts(&self) -> (usize, usize, usize) {
        let e = self.parsed.diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
        let w = self.parsed.diagnostics.iter().filter(|d| d.severity == Severity::Warning).count();
        let i = self.parsed.diagnostics.iter().filter(|d| d.severity == Severity::Info).count();
        (e, w, i)
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("TSPL 指令");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} 行", self.source.lines().count())).weak(),
                );
            });
        });
        let available = ui.available_size();
        let response = ui.add_sized(
            available,
            TextEdit::multiline(&mut self.source)
                .code_editor()
                .desired_rows(10)
                .lock_focus(true)
                .font(TextStyle::Monospace),
        );
        if response.changed() {
            self.dirty_since = Some(Instant::now());
        }
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        let pages = self.parsed.doc.pages.len();
        ui.horizontal(|ui| {
            if ui.add_enabled(self.page_index > 0, egui::Button::new("◀")).clicked() {
                self.page_index -= 1;
            }
            ui.label(format!("第 {} / {} 页", self.page_index + 1, pages.max(1)));
            if ui.add_enabled(self.page_index + 1 < pages, egui::Button::new("▶")).clicked() {
                self.page_index += 1;
            }
            ui.separator();
            if ui.button("适应窗口").clicked() {
                self.preview.zoom = Zoom::Fit;
                self.preview.pan = egui::Vec2::ZERO;
            }
            ui.label(
                RichText::new("滚轮缩放 · 拖动平移 · 双击复位 · 悬停查看元素").weak(),
            );
        });
        if pages == 0 {
            ui.label("没有可预览的页面");
            return;
        }
        let page = &self.parsed.doc.pages[self.page_index.min(pages - 1)];
        let response = preview::show(ui, page, self.dpi, &mut self.preview);
        if let Some(h) = &self.preview.hover {
            let (x0, y0, x1, y1) = h.bounds;
            response.on_hover_text(format!(
                "第 {} 行：{}\n位置 ({:.0}, {:.0}) ~ ({:.0}, {:.0}) 点",
                h.line, h.description, x0, y0, x1, y1
            ));
        }
    }

    fn diagnostics_panel(&mut self, ui: &mut egui::Ui) {
        let (errors, warnings, infos) = self.counts();
        ui.horizontal(|ui| {
            ui.heading("诊断");
            ui.label(format!("{} 错误 · {} 警告 · {} 提示", errors, warnings, infos));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("行号对应左侧编辑器").weak());
            });
        });
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("diagnostics")
                    .striped(true)
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for d in &self.parsed.diagnostics {
                            let (icon, color) = match d.severity {
                                Severity::Error => ("✖", Color32::from_rgb(235, 90, 90)),
                                Severity::Warning => ("⚠", Color32::from_rgb(235, 180, 60)),
                                Severity::Info => ("ℹ", Color32::from_rgb(90, 160, 235)),
                            };
                            ui.label(RichText::new(icon).color(color).strong());
                            ui.monospace(if d.line == 0 { "-".into() } else { format!("第 {} 行", d.line) });
                            ui.label(&d.message);
                            ui.end_row();
                        }
                    });
            });
    }
}

impl eframe::App for TsplApp {
    /// 每帧绘制前执行：键盘快捷键、延迟解析、窗口标题。
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);
        if let Some(t) = self.dirty_since {
            let elapsed = t.elapsed();
            if elapsed >= REPARSE_DELAY {
                self.reparse();
                self.dirty_since = None;
            } else {
                ctx.request_repaint_after(REPARSE_DELAY - elapsed);
            }
        }
        if self.status.as_ref().is_some_and(|(t, _, _)| t.elapsed() >= STATUS_TTL) {
            self.status = None;
            ctx.request_repaint_after(STATUS_TTL);
        }

        let title = match &self.path {
            Some(p) => format!(
                "{} - TSPL 标签预览",
                p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            ),
            None => "TSPL 标签预览".to_string(),
        };
        ctx.send_viewport_cmd(ViewportCommand::Title(title));
    }

    /// 绘制界面。
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        use egui::containers::{CentralPanel, Panel};
        Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        Panel::bottom("diagnostics")
            .resizable(true)
            .default_size(150.0)
            .min_size(48.0)
            .show(ui, |ui| self.diagnostics_panel(ui));
        Panel::left("editor")
            .resizable(true)
            .default_size(440.0)
            .size_range(260.0..=760.0)
            .show(ui, |ui| self.editor(ui));
        CentralPanel::default().show(ui, |ui| self.preview_panel(ui));
    }
}

/// 安装字体：系统 CJK / 等宽 / 无衬线字体，并注册预览用的自定义字体族。
/// 找不到 CJK 字体时返回提示信息。
pub fn setup_fonts(ctx: &egui::Context) -> Option<String> {
    let cjk = load_first_font(&[
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/simsun.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ]);
    let mono = load_first_font(&["C:/Windows/Fonts/consola.ttf", "/System/Library/Fonts/Menlo.ttc", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]);
    let sans = load_first_font(&["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf", "/System/Library/Fonts/Helvetica.ttc", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]);

    let mut fonts = FontDefinitions::default();
    let mut warning = None;
    match cjk {
        Some(bytes) => {
            fonts.font_data.insert("tspl_cjk".into(), Arc::new(FontData::from_owned(bytes)));
            // 界面文字也优先使用中文字体，保证中文正常显示
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                if let Some(list) = fonts.families.get_mut(&family) {
                    list.insert(0, "tspl_cjk".into());
                }
            }
            fonts.families.insert(FontFamily::Name("tspl_cjk".into()), vec!["tspl_cjk".into(), "tspl_mono".into()]);
            fonts.families.insert(FontFamily::Name("tspl_mono".into()), vec!["tspl_mono".into(), "tspl_cjk".into()]);
            fonts.families.insert(FontFamily::Name("tspl_ttf".into()), vec!["tspl_sans".into(), "tspl_cjk".into()]);
        }
        None => {
            warning = Some("未找到系统中文字体，中文可能显示为方框".to_string());
            // 退化：自定义字体族指向默认字体
            let props = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
            let monos = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
            fonts.families.insert(FontFamily::Name("tspl_cjk".into()), props.clone());
            fonts.families.insert(FontFamily::Name("tspl_mono".into()), monos);
            fonts.families.insert(FontFamily::Name("tspl_ttf".into()), props);
        }
    }
    if let Some(bytes) = mono {
        fonts.font_data.insert("tspl_mono".into(), Arc::new(FontData::from_owned(bytes)));
    }
    if let Some(bytes) = sans {
        fonts.font_data.insert("tspl_sans".into(), Arc::new(FontData::from_owned(bytes)));
    }
    ctx.set_fonts(fonts);
    warning
}

fn load_first_font(candidates: &[&str]) -> Option<Vec<u8>> {
    candidates.iter().find_map(|p| std::fs::read(p).ok())
}
