//! 离屏渲染工具：把内置示例渲染为 PNG，用于视觉回归与 README 配图。
//!
//! 用法：`cargo run --example snapshot -- [输出目录]`
//! 每个示例输出一张图片；多页示例会输出每一页。

use std::path::PathBuf;
use std::sync::Arc;

use tspl_preview::app::{setup_fonts, TsplApp, EXAMPLES};

struct Snapshot {
    app: TsplApp,
    out_dir: PathBuf,
    /// 当前示例索引
    example: usize,
    /// 当前页码
    page: usize,
    frames: usize,
}

impl Snapshot {
    fn next(&mut self) -> bool {
        let pages = self.app.pages();
        if self.page + 1 < pages {
            self.page += 1;
        } else {
            self.page = 0;
            self.example += 1;
        }
        if self.example >= EXAMPLES.len() {
            return false;
        }
        self.app.load_source(EXAMPLES[self.example].1);
        self.app.set_page(self.page);
        true
    }

    fn file_name(&self) -> PathBuf {
        self.out_dir.join(format!("{}-{}.png", self.example + 1, self.page + 1))
    }
}

impl eframe::App for Snapshot {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        let ctx = ui.ctx().clone();
        self.frames += 1;
        // 第 8 帧：界面已稳定，请求截图；截图回调到达后切换到下一页
        if self.frames == 8 {
            let path = self.file_name();
            ctx.request_screenshot(move |image: Arc<egui::ColorImage>| {
                let (w, h) = (image.width() as u32, image.height() as u32);
                let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                let img = image::RgbaImage::from_raw(w, h, bytes).expect("尺寸不匹配");
                img.save(&path).expect("写入 PNG 失败");
                eprintln!("已保存 {}", path.display());
            });
        }
        if self.frames >= 12 {
            self.frames = 0;
            if !self.next() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let out_dir = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("target/snapshots"));
    std::fs::create_dir_all(&out_dir).expect("创建输出目录失败");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 860.0])
            .with_title("TSPL 预览快照"),
        ..Default::default()
    };
    eframe::run_native(
        "snapshot",
        options,
        Box::new(move |cc| {
            let _ = setup_fonts(&cc.egui_ctx);
            Ok(Box::new(Snapshot {
                app: TsplApp::with_source(EXAMPLES[0].1),
                out_dir,
                example: 0,
                page: 0,
                frames: 0,
            }))
        }),
    )
}
