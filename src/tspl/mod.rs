//! TSPL 解析核心（不依赖任何 UI 框架，可单独测试）。
//!
//! ```text
//! 源码文本 ──lex()──▶ Vec<RawCommand> ──parse()──▶ LabelDocument + Vec<Diagnostic>
//!            lexer.rs               parser.rs        model.rs
//!                                    │
//!            ┌───────────────────────┼────────────────────┐
//!        barcode/                qrcode/                fonts.rs
//! ```
//! 渲染层（`preview.rs`）只消费 [`model::LabelDocument`]。

pub mod barcode;
pub mod fonts;
pub mod lexer;
pub mod model;
pub mod parser;
pub mod qrcode;

pub use parser::{parse, parse_with, Diagnostic, ParseResult, Severity};
