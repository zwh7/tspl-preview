//! TSPL 词法层：把源文本切分为 `RawCommand` 序列。
//!
//! 本层只负责"切分"，不理解任何语义；语义解析见 [`super::parser`]。
//!
//! 规则：
//! - 按行切分；空行、`//`、`;`、`#` 开头的行以及 `REM` 行视为注释。
//! - 行首的标识符为命令名（统一转为大写），其余部分为逗号分隔的参数列表。
//! - 双引号包裹的参数为 [`Arg::Str`]，可识别 `""` 转义；纯数字为 [`Arg::Number`]；
//!   其余（如 `mm`、`L`、`AUTO`）为 [`Arg::Word`]；空参数为 [`Arg::Missing`]。
//! - `DOWNLOAD` 命令会吞掉后续各行中的字节数据，直到遇到 `EOP`。

/// 单个参数。
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    /// 纯数字，例如 `40`、`1.5`
    Number(f64),
    /// 双引号包裹的字符串
    Str(String),
    /// 未加引号的关键字，例如 `mm`、`inch`、`L`、`AUTO`
    Word(String),
    /// 空参数（连续逗号）
    Missing,
}

impl Arg {
    /// 返回 `f64` 数值（仅 [`Arg::Number`]）。
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Arg::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// 返回字符串内容（[`Arg::Str`] 去引号后的内容，或 [`Arg::Word`] 原文）。
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Arg::Str(s) | Arg::Word(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// 一条未经解释的原始命令。
#[derive(Debug, Clone, PartialEq)]
pub struct RawCommand {
    /// 大写命令名，如 `TEXT`、`BARCODE`
    pub name: String,
    /// 参数列表
    pub args: Vec<Arg>,
    /// 所在行号（从 1 开始）
    pub line: usize,
    /// 原始行文本
    pub raw: String,
    /// 仅 `DOWNLOAD` 使用：随命令传输的二进制数据
    pub payload: Vec<u8>,
}

/// 将 TSPL 源码切分为命令序列。
pub fn lex(source: &str) -> Vec<RawCommand> {
    let mut out = Vec::new();
    let lines: Vec<&str> = source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let mut i = 0;
    while i < lines.len() {
        let line_no = i + 1;
        let raw = lines[i];
        i += 1;

        let trimmed = raw.trim();
        if trimmed.is_empty() || is_comment(trimmed) {
            continue;
        }

        let (name, rest) = split_command(trimmed);
        let name = name.to_ascii_uppercase();
        let mut cmd = RawCommand {
            name: name.clone(),
            args: parse_args(rest),
            line: line_no,
            raw: raw.to_string(),
            payload: Vec::new(),
        };

        if cmd.name == "DOWNLOAD" {
            // DOWNLOAD "FILE.BMP",size,<byte>,<byte>,...
            // 第 2 个参数是文件大小，其后（含后续各行）都是字节数据，直到 EOP
            if cmd.args.len() > 2 {
                for a in &cmd.args[2..] {
                    if let Some(n) = a.as_f64() {
                        cmd.payload.push(wrap_byte(n));
                    }
                }
            }
            while i < lines.len() {
                let l = lines[i].trim();
                i += 1;
                if l.to_ascii_uppercase() == "EOP" {
                    break;
                }
                for tok in l.split(',') {
                    let tok = tok.trim();
                    if tok.is_empty() {
                        continue;
                    }
                    if let Ok(n) = tok.parse::<f64>() {
                        cmd.payload.push(wrap_byte(n));
                    } else if let Some(n) = parse_hex_byte(tok) {
                        cmd.payload.push(n);
                    }
                }
            }
        }

        out.push(cmd);
    }
    out
}

fn is_comment(s: &str) -> bool {
    s.starts_with("//") || s.starts_with(';') || s.starts_with('#') || {
        let mut it = s.splitn(2, char::is_whitespace);
        matches!(it.next(), Some(w) if w.eq_ignore_ascii_case("rem"))
    }
}

/// 拆出命令名与参数文本。
fn split_command(s: &str) -> (&str, &str) {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(s.len());
    // 命令名不含点；但如果整行只有标识符，上面可能把点吞进去了
    let name = s[..end].trim_end_matches('.');
    (name, s[name.len()..].trim_start())
}

/// 解析逗号分隔的参数列表。
fn parse_args(s: &str) -> Vec<Arg> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_string = false;
    let mut quoted = false;
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' if in_string => {
                if chars.peek() == Some(&'"') {
                    // "" 转义为单个引号
                    chars.next();
                    cur.push('"');
                } else {
                    in_string = false;
                }
            }
            '"' => {
                in_string = true;
                quoted = true;
            }
            ',' if !in_string => {
                args.push(finish_arg(&cur, quoted));
                cur.clear();
                quoted = false;
            }
            _ => cur.push(c),
        }
    }
    // 行尾的参数（可能为空）
    if !cur.trim().is_empty() || quoted || !args.is_empty() && s.trim_end().ends_with(',') {
        args.push(finish_arg(&cur, quoted));
    }
    args
}

fn finish_arg(cur: &str, quoted: bool) -> Arg {
    if quoted {
        return Arg::Str(cur.to_string());
    }
    let t = cur.trim();
    if t.is_empty() {
        return Arg::Missing;
    }
    match t.parse::<f64>() {
        Ok(n) => Arg::Number(n),
        Err(_) => Arg::Word(t.to_string()),
    }
}

fn wrap_byte(n: f64) -> u8 {
    if n.is_finite() {
        // 有些系统用有符号 byte 表示（如 -1 表示 0xFF）
        (n as i64) as u8
    } else {
        0
    }
}

fn parse_hex_byte(tok: &str) -> Option<u8> {
    let t = tok.trim();
    let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"))?;
    u8::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_name_and_args() {
        let cmds = lex("SIZE 40 mm, 30 mm\r\ntext 10,20,\"3\",0,1,1,\"Hi\"\nCLS\n");
        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[0].name, "SIZE");
        assert_eq!(cmds[0].args, vec![Arg::Word("40 mm".into()), Arg::Word("30 mm".into())]);
        assert_eq!(cmds[1].name, "TEXT");
        assert_eq!(cmds[1].args[0], Arg::Number(10.0));
        assert_eq!(cmds[1].args[6], Arg::Str("Hi".into()));
        assert_eq!(cmds[2].args, Vec::<Arg>::new());
    }

    #[test]
    fn handles_comments_and_quotes() {
        let cmds = lex("; 注释\n# another\nREM remark\nTEXT 1,2,\"a\"\"b\",0,1,1,\"x\"\n// x\n");
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].args[2], Arg::Str("a\"b".into()));
    }

    #[test]
    fn keeps_missing_args() {
        let cmds = lex("BARCODE 1,2,\"128\",40,1,0,2,4,\"\",");
        assert_eq!(cmds[0].args[8], Arg::Str(String::new()));
        assert_eq!(cmds[0].args[9], Arg::Missing);
    }

    #[test]
    fn collects_download_payload() {
        let src = "DOWNLOAD \"A.BMP\",4,255\n0,1,\n-1\nEOP\nCLS\n";
        let cmds = lex(src);
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0].name, "DOWNLOAD");
        assert_eq!(cmds[0].args[0], Arg::Str("A.BMP".into()));
        assert_eq!(cmds[0].payload, vec![255, 0, 1, 255]);
        assert_eq!(cmds[1].name, "CLS");
    }
}
