//! TSPL 标签模板实时预览工具。
//!
//! - [`tspl`]：TSPL 解析核心（词法 → 语义 → 中间表示），不含 UI 依赖
//! - [`preview`]：把中间表示绘制到 egui 画布
//! - [`app`]：桌面应用（编辑器、预览、诊断面板）

pub mod app;
pub mod preview;
pub mod tspl;
