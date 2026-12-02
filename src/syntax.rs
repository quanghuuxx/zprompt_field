//! Tô màu cú pháp shell. Port từ `termine_core/src/lexer.rs` của termine (bỏ phần
//! trạng thái mở/đóng phục vụ Enter thông minh).
//!
//! Lexer 2 tầng: (a) cấu trúc, (b) phân loại ngữ nghĩa theo vị trí + hình dạng.
//!
//! Mọi ký tự đặc biệt đều là ASCII nên quét theo byte là an toàn với UTF-8: byte tiếp nối
//! của ký tự nhiều byte không bao giờ trùng ký tự đặc biệt, và span luôn dừng ở ranh giới ASCII.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StructKind {
    Word,
    /// Đoạn trong nháy đơn/kép, gồm cả dấu nháy (có thể chưa đóng).
    Str,
    /// `$NAME`, `${...}`, `$?`...
    Variable,
    Whitespace,
    Newline,
    /// `\` + xuống dòng, hoặc `\` lẻ ở cuối buffer.
    Continuation,
    Pipe,
    And,
    Or,
    Amp,
    Semicolon,
    RedirectIn,
    RedirectOut,
    /// `(` hoặc `$(`.
    OpenParen,
    CloseParen,
    OpenBrace,
    CloseBrace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StructTok {
    kind: StructKind,
    span: Range<usize>,
}

fn lex(text: &str) -> Vec<StructTok> {
    use StructKind::*;
    let b = text.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let next = b.get(i + 1).copied();
        let kind = match b[i] {
            b' ' | b'\t' => {
                while i < b.len() && matches!(b[i], b' ' | b'\t') {
                    i += 1;
                }
                Whitespace
            }
            b'\n' => {
                i += 1;
                Newline
            }
            b'\\' if next.is_none() => {
                i += 1;
                Continuation
            }
            b'\\' if next == Some(b'\n') => {
                i += 2;
                Continuation
            }
            b'\'' => {
                // Trong nháy đơn `\` là literal: chỉ tìm nháy đóng.
                match text[i + 1..].find('\'') {
                    Some(j) => i += j + 2,
                    None => i = b.len(),
                }
                Str
            }
            b'"' => {
                i = scan_double_quote(b, i + 1);
                Str
            }
            b'|' if next == Some(b'|') => {
                i += 2;
                Or
            }
            b'&' if next == Some(b'&') => {
                i += 2;
                And
            }
            b'>' if next == Some(b'>') => {
                i += 2;
                RedirectOut
            }
            b'$' if next == Some(b'(') => {
                i += 2;
                OpenParen
            }
            b'$' if is_dollar_start(b, i) => {
                i = scan_variable(b, i);
                Variable
            }
            c @ (b'|' | b'&' | b';' | b'<' | b'>' | b'(' | b')' | b'{' | b'}') => {
                i += 1;
                match c {
                    b'|' => Pipe,
                    b'&' => Amp,
                    b';' => Semicolon,
                    b'<' => RedirectIn,
                    b'>' => RedirectOut,
                    b'(' => OpenParen,
                    b')' => CloseParen,
                    b'{' => OpenBrace,
                    _ => CloseBrace,
                }
            }
            _ => {
                i = scan_word(b, i);
                Word
            }
        };
        toks.push(StructTok { kind, span: start..i });
    }
    toks
}

/// Trong nháy kép, `\` escape ký tự kế tiếp (`\"`, `\\`, `\$`, `` \` ``); các ký tự khác
/// sau `\` không đặc biệt nên bỏ qua chung một cách là tương đương.
fn scan_double_quote(b: &[u8], mut j: usize) -> usize {
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            _ => j += 1,
        }
    }
    b.len()
}

fn is_dollar_start(b: &[u8], i: usize) -> bool {
    matches!(
        b.get(i + 1),
        Some(c) if c.is_ascii_alphanumeric() || b"_{?$#@*!-".contains(c)
    )
}

fn scan_variable(b: &[u8], i: usize) -> usize {
    let j = i + 1;
    match b[j] {
        b'{' => match b[j..].iter().position(|&c| c == b'}') {
            Some(k) => j + k + 1,
            None => b.len(),
        },
        c if c.is_ascii_alphanumeric() || c == b'_' => {
            j + b[j..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                .count()
        }
        _ => j + 1,
    }
}

fn scan_word(b: &[u8], mut j: usize) -> usize {
    while j < b.len() {
        match b[j] {
            b'\\' if j + 1 < b.len() && b[j + 1] != b'\n' => j += 2,
            b'\\' => break,
            b'$' if is_dollar_start(b, j) || b.get(j + 1) == Some(&b'(') => break,
            b' ' | b'\t' | b'\n' | b'\'' | b'"' | b'|' | b'&' | b';' | b'<' | b'>' | b'('
            | b')' | b'{' | b'}' => break,
            _ => j += 1,
        }
    }
    j
}

/// Token có màu của `text`; khoảng trắng không sinh token.
pub fn highlight(text: &str) -> Vec<Token> {
    classify(text, &lex(text))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Command,
    Subcommand,
    Flag,
    Path,
    Url,
    String,
    Operator,
    Variable,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Range<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Command,
    Subcommand,
    Arg,
}

/// Gán loại cho từng token. Khoảng trắng/xuống dòng không sinh token.
fn classify(text: &str, toks: &[StructTok]) -> Vec<Token> {
    use StructKind as S;
    let mut slot = Slot::Command;
    // Các mảnh dính liền (vd `--msg=` + `"x"`) là cùng một từ shell: chỉ mảnh đầu chiếm slot.
    let mut in_word = false;
    let mut out = Vec::new();
    for t in toks {
        let kind = match t.kind {
            S::Whitespace | S::Continuation => {
                in_word = false;
                continue;
            }
            S::Newline => {
                in_word = false;
                slot = Slot::Command;
                continue;
            }
            S::Pipe | S::And | S::Or | S::Amp | S::Semicolon | S::OpenParen | S::OpenBrace => {
                in_word = false;
                slot = Slot::Command;
                TokenKind::Operator
            }
            S::CloseParen | S::CloseBrace | S::RedirectIn | S::RedirectOut => {
                in_word = false;
                TokenKind::Operator
            }
            S::Word | S::Str | S::Variable => {
                let first = !in_word;
                in_word = true;
                let kind = match t.kind {
                    S::Str => TokenKind::String,
                    S::Variable => TokenKind::Variable,
                    _ => word_kind(&text[t.span.clone()], first.then_some(slot)),
                };
                if first {
                    slot = match slot {
                        Slot::Command => Slot::Subcommand,
                        _ => Slot::Arg,
                    };
                }
                kind
            }
        };
        out.push(Token { kind, span: t.span.clone() });
    }
    out
}

/// `slot` = None khi từ này là mảnh nối tiếp của một từ shell trước đó.
fn word_kind(word: &str, slot: Option<Slot>) -> TokenKind {
    if slot == Some(Slot::Command) {
        TokenKind::Command
    } else if slot.is_some() && word.starts_with('-') {
        TokenKind::Flag
    } else if is_url(word) {
        TokenKind::Url
    } else if is_path(word) {
        TokenKind::Path
    } else if slot == Some(Slot::Subcommand) {
        TokenKind::Subcommand
    } else {
        TokenKind::Plain
    }
}

fn is_url(word: &str) -> bool {
    if word.starts_with("git@") && word.contains(':') {
        return true;
    }
    word.find("://").is_some_and(|i| {
        i > 0
            && word[..i]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    })
}

fn is_path(word: &str) -> bool {
    word == "~" || word.contains('/')
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(text: &str) -> Vec<(&str, TokenKind)> {
        highlight(text)
            .into_iter()
            .map(|t| (&text[t.span], t.kind))
            .collect()
    }

    #[test]
    fn git_commit_tokens() {
        assert_eq!(
            kinds(r#"git commit -m "msg""#),
            [("git", Command), ("commit", Subcommand), ("-m", Flag), (r#""msg""#, String)]
        );
    }

    #[test]
    fn pipeline_with_path_url_variable() {
        assert_eq!(
            kinds("ls ./src https://x.io $HOME | wc -l"),
            [
                ("ls", Command),
                ("./src", Path),
                ("https://x.io", Url),
                ("$HOME", Variable),
                ("|", Operator),
                ("wc", Command),
                ("-l", Flag),
            ]
        );
    }

    #[test]
    fn path_and_flag_shapes() {
        for p in ["./a", "../a", "~/a", "/a", "a/b", "~"] {
            assert_eq!(kinds(&format!("cat x {p}"))[2], (p, Path), "{p}");
        }
        for f in ["-x", "--long"] {
            assert_eq!(kinds(&format!("cat {f}"))[1], (f, Flag), "{f}");
        }
        assert_eq!(kinds("git clone git@github.com:a/b")[2].1, Url);
    }

    #[test]
    fn command_position_after_operators_and_newline() {
        let k = kinds("a && b; c || d\ne");
        let cmds: Vec<_> = k.iter().filter(|(_, k)| *k == Command).map(|(s, _)| *s).collect();
        assert_eq!(cmds, ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn glued_pieces_share_one_slot() {
        assert_eq!(
            kinds(r#"git --msg="x" push"#),
            [("git", Command), ("--msg=", Flag), (r#""x""#, String), ("push", Plain)]
        );
    }

    #[test]
    fn subshell_and_braced_variable() {
        assert_eq!(
            kinds("echo $(date) ${HOME}"),
            [
                ("echo", Command),
                ("$(", Operator),
                ("date", Command),
                (")", Operator),
                ("${HOME}", Variable),
            ]
        );
    }
}
