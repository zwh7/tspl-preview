# TSPL Preview

TSPL 标签模板实时预览器：在编辑器里修改 TSPL 指令，右侧即时渲染出标签打印效果。
使用 Rust + [eframe/egui](https://github.com/emilk/egui) 构建，解析、编码与渲染均为纯 Rust 实现，无外部运行时依赖。

## 功能

- **实时预览**：编辑 TSPL 后自动重新解析（200 ms 防抖），支持多页（`PRINT` 分页）、`DIRECTION 0/1`、`REFERENCE`、`SHIFT`
- **支持的元素**
  - `TEXT`：内置点阵字体 `1`~`8`、可缩放字体 `TSS24.BF2` 等、`TTF`；`x_mul/y_mul`、旋转 0/90/180/270、反白
  - `BLOCK`：按矩形宽度自动换行（西文在空格处断行，中文任意位置断行），超出高度的行被裁剪
  - `BARCODE`：Code128（Auto/C/A/B）、Code39、Code93、EAN13、EAN8、UPCA、ITF、Codabar（NW-7），含人眼可读字符
  - `QRCODE`：ISO 18004，版本 1–40，数字/字母数字/字节模式，纠错等级 L/M/Q/H，自动择优掩码
  - `LINE`、`BOX`、`BAR`
  - `BITMAP`（内联点阵数据）、`PUTBMP`（BMP/PNG 文件，相对于 TSPL 文件所在目录解析）、`DOWNLOAD` 虚拟磁盘（如 `DOWNLOAD "logo.bmp"` 后可 `PUTBMP x,y,"logo.bmp"`）
- **画布**：滚轮缩放、拖动平移、双击/按钮适应窗口、多页切换、打印头分辨率切换（203/300/600 dpi）、悬停高亮元素
- **诊断**：错误 / 警告 / 提示三级列表，点击可定位到对应行；无法编码的条码、缺失的图片在画布上以红框占位
- **文件**：`Ctrl+O` 打开 `.tspl`/`.txt`，`Ctrl+S` 保存，另存为

## 快速开始

```bash
cargo run --release
```

启动后从工具栏"示例"下拉框加载内置示例，或直接打开自己的 `.tspl` 文件。

离屏渲染示例为 PNG（便于回归对比或生成文档截图）：

```bash
cargo run --example snapshot -- target/snapshots
```

## 项目结构

```
src/
├── main.rs            程序入口
├── lib.rs             模块导出（tspl 解析库 + app/preview UI）
├── app.rs             应用框架：工具栏、编辑器、面板布局、快捷键、示例
├── preview.rs         画布渲染：坐标变换、缩放平移、各元素绘制
└── tspl/              解析库（不依赖 UI，可单独复用）
    ├── lexer.rs       词法：命令切分、参数类型、注释、DOWNLOAD 数据收集
    ├── model.rs       文档模型：LabelDocument / Page / Element / FontSpec
    ├── parser.rs      语法：命令注册表与各指令处理函数、诊断信息
    ├── fonts.rs       TSPL 字体名 → 近似度量
    ├── barcode/       条码编码器（每种子码制一个文件）
    └── qrcode/        QR 编码器（数据编码、Reed-Solomon、掩码评分）

examples/               内置示例 TSPL 与离屏快照工具
tests/                  QR 参考矩阵比对测试
scripts/qr_ref.py       生成 QR 参考矩阵的脚本（需 python-qrcode）
```

解析库独立于 UI，可在其他项目中作为库使用：

```rust
let result = tspl_preview::tspl::parse(source);            // 仅解析字符串
let result = tspl_preview::tspl::parse_with(source, Some(dir.as_path())); // 解析相对路径的图片
for d in &result.diagnostics { /* d.severity, d.line, d.message */ }
for page in &result.document.pages { /* page.elements */ }
```

## 扩展新指令

所有指令都在 `src/tspl/parser.rs` 的 `HANDLERS` 注册表中，新增一条指令只需三步：

1. 在 `model.rs` 的 `ElementKind` 中添加元素类型（若是页面级设置则改 `Page` 字段）
2. 在 `parser.rs` 编写处理函数，签名统一为 `fn(&mut ParseCtx, &RawCommand)`，用 `pos/num/text_arg/rotation/mult` 等辅助函数读取参数，失败时调用 `ctx.error(cmd, "..")` 并给出格式提示
3. 在 `HANDLERS` 中登记 `("NAME", handler)`；若暂不实现，加入 `UNSUPPORTED`（给出警告）或 `IGNORED`（静默跳过）

渲染侧在 `preview.rs` 的 `draw_element` 中为新类型补充绘制逻辑；`Element::local_size` 需返回元素尺寸，用于悬停高亮与包围盒。

条码与二维码的编码器与 UI 无关，各自带有单元测试；新增码制时在 `barcode/mod.rs` 的 `encode` 中分发即可。

## 已知限制

- 打印机点阵字体无法逐点复刻，预览按 TSC 手册给出的字号用系统字体近似（布局尺寸一致，笔画形状略有差异）
- `PDF417`、`DMATRIX`、`MAXICODE`、`ERASE`、`REVERSE`、`PUTPCX` 等指令会给出"暂不支持"警告并跳过
- 打印机控制类指令（`SPEED`、`DENSITY`、`CUT` 等）与打印输出无关，直接忽略
- 诊断中的行号指向源文件行；被忽略的指令不会出现在画布上

## 测试

```bash
cargo test                # 单元测试 + QR 参考矩阵比对
cargo build --release
```

## 许可证

MIT
