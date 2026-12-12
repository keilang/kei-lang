use crate::diag::{Diag, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(i64),
    Str(String),
    // keywords
    Extern,
    Inout,
    Fn,
    Let,
    Var,
    If,
    Else,
    While,
    Return,
    Requires,
    Ensures,
    Invariant,
    Decreases,
    Assert,
    True,
    False,
    Forall,
    Exists,
    In,
    Type,
    Where,
    Property,
    Struct,
    Enum,
    Match,
    Spec,
    Is,
    Pub,
    Import,
    // symbols
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Arrow,
    Assign,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    AndAnd,
    OrOr,
    Implies,
    DotDot,
    Dot,
    LBracket,
    RBracket,
    FatArrow,
    Amp,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// A string literal with `"` and `\` escaped and other non-printable bytes as `\xNN`.
pub fn quote(s: &str) -> String {
    let mut e = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' | b'\\' => {
                e.push('\\');
                e.push(b as char)
            }
            32..=126 => e.push(b as char),
            _ => e.push_str(&format!("\\x{b:02x}")),
        }
    }
    e.push('"');
    e
}

/// One token per line, `line:col kind`, for comparing lexers (`kei tokens`).
pub fn dump(toks: &[Token]) -> String {
    use std::fmt::Write;
    let mut o = String::with_capacity(toks.len() * 16);
    for t in toks {
        let _ = write!(o, "{}:{} ", t.span.line, t.span.col);
        match &t.tok {
            Tok::Ident(s) => {
                o.push_str("ident ");
                o.push_str(s);
            }
            Tok::Int(v) => {
                let _ = write!(o, "int {v}");
            }
            Tok::Str(s) => {
                o.push_str("str ");
                o.push_str(&quote(s));
            }
            Tok::Eof => o.push_str("eof"),
            other => {
                o.push_str("sym ");
                o.push_str(crate::parser::tok_text(other));
            }
        }
        o.push('\n');
    }
    o
}

pub fn lex(src: &str, file: u16) -> Result<Vec<Token>, Diag> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut out = Vec::with_capacity(len / 4 + 8);
    while i < len {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            if b == b'\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' {
                if bytes[i] < 0x80 {
                    i += 1;
                    col += 1;
                } else {
                    let ch = src[i..].chars().next().unwrap();
                    i += ch.len_utf8();
                    col += 1;
                }
            }
            continue;
        }
        let span = Span { line, col, file };
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            col += (i - start) as u32;
            let s = &src[start..i];
            let tok = match s {
                "fn" => Tok::Fn,
                "let" => Tok::Let,
                "var" => Tok::Var,
                "if" => Tok::If,
                "else" => Tok::Else,
                "while" => Tok::While,
                "return" => Tok::Return,
                "requires" => Tok::Requires,
                "ensures" => Tok::Ensures,
                "invariant" => Tok::Invariant,
                "decreases" => Tok::Decreases,
                "assert" => Tok::Assert,
                "true" => Tok::True,
                "false" => Tok::False,
                "forall" => Tok::Forall,
                "exists" => Tok::Exists,
                "in" => Tok::In,
                "type" => Tok::Type,
                "where" => Tok::Where,
                "property" => Tok::Property,
                "struct" => Tok::Struct,
                "enum" => Tok::Enum,
                "match" => Tok::Match,
                "spec" => Tok::Spec,
                "is" => Tok::Is,
                "pub" => Tok::Pub,
                "import" => Tok::Import,
                "extern" => Tok::Extern,
                "inout" => Tok::Inout,
                _ => Tok::Ident(s.to_string()),
            };
            out.push(Token { tok, span });
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            let mut v: i128 = 0;
            let mut overflow = false;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                if bytes[i] != b'_' {
                    let d = (bytes[i] - b'0') as i128;
                    if let Some(nv) = v.checked_mul(10).and_then(|x| x.checked_add(d)) {
                        v = nv;
                    } else {
                        overflow = true;
                    }
                }
                i += 1;
            }
            col += (i - start) as u32;
            if overflow {
                return Err(Diag::error("K0102", span, "integer literal too large"));
            }
            // Allow 9223372036854775808 only as operand of unary minus: parse as i128 and check later.
            if v > i64::MAX as i128 + 1 {
                return Err(Diag::error("K0102", span, "integer literal does not fit in Int (64-bit)"));
            }
            // Encode MIN magnitude specially: parser handles `-9223372036854775808`.
            let v = if v == i64::MAX as i128 + 1 { i64::MIN } else { v as i64 };
            out.push(Token { tok: Tok::Int(v), span });
            continue;
        }
        // character literal: an ASCII byte as an Int, e.g. 'a' == 97
        if b == b'\'' {
            let (val, n) = match (bytes.get(i + 1), bytes.get(i + 2), bytes.get(i + 3)) {
                (Some(b'\\'), Some(&e), Some(b'\'')) => {
                    let v = match e {
                        b'n' => 10,
                        b't' => 9,
                        b'r' => 13,
                        b'0' => 0,
                        b'\\' => 92,
                        b'\'' => 39,
                        b'"' => 34,
                        _ => {
                            let ch = src[i + 2..].chars().next().unwrap_or(e as char);
                            return Err(Diag::error("K0101", span, format!("unknown escape `\\{ch}` in character literal")));
                        }
                    };
                    (v, 4)
                }
                (Some(&ch), Some(b'\''), _) if ch < 0x80 && ch != b'\\' => (ch as i64, 3),
                _ => return Err(Diag::error("K0101", span, "a character literal must be one ASCII character, e.g. 'a' or '\\n'")),
            };
            for _ in 0..n {
                if bytes[i] == b'\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += 1;
            }
            out.push(Token { tok: Tok::Int(val), span });
            continue;
        }
        if b == b'"' {
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut seg_start = i;
            loop {
                if i >= len {
                    return Err(Diag::error("K0103", span, "unterminated string literal"));
                }
                let chb = bytes[i];
                if chb == b'"' {
                    s.push_str(&src[seg_start..i]);
                    i += 1;
                    col += 1;
                    break;
                }
                if chb == b'\\' && i + 1 < len {
                    s.push_str(&src[seg_start..i]);
                    i += 1;
                    col += 1;
                    let eb = bytes[i];
                    if eb < 0x80 {
                        s.push(match eb {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'0' => '\0',
                            b'"' => '"',
                            b'\\' => '\\',
                            other => other as char,
                        });
                        if eb == b'\n' {
                            line += 1;
                            col = 1;
                        } else {
                            col += 1;
                        }
                        i += 1;
                    } else {
                        let ech = src[i..].chars().next().unwrap();
                        s.push(ech);
                        i += ech.len_utf8();
                        col += 1;
                    }
                    seg_start = i;
                    continue;
                }
                if chb < 0x80 {
                    if chb == b'\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    i += 1;
                } else {
                    let ch = src[i..].chars().next().unwrap();
                    i += ch.len_utf8();
                    col += 1;
                }
            }
            out.push(Token { tok: Tok::Str(s), span });
            continue;
        }
        let two = bytes.get(i + 1).copied();
        let three = bytes.get(i + 2).copied();
        let (tok, n) = match (b, two, three) {
            (b'=', Some(b'='), Some(b'>')) => (Tok::Implies, 3),
            (b'-', Some(b'>'), _) => (Tok::Arrow, 2),
            (b'=', Some(b'>'), _) => (Tok::FatArrow, 2),
            (b'=', Some(b'='), _) => (Tok::EqEq, 2),
            (b'!', Some(b'='), _) => (Tok::NotEq, 2),
            (b'<', Some(b'='), _) => (Tok::Le, 2),
            (b'>', Some(b'='), _) => (Tok::Ge, 2),
            (b'&', Some(b'&'), _) => (Tok::AndAnd, 2),
            (b'|', Some(b'|'), _) => (Tok::OrOr, 2),
            (b'.', Some(b'.'), _) => (Tok::DotDot, 2),
            (b'.', _, _) => (Tok::Dot, 1),
            (b'[', _, _) => (Tok::LBracket, 1),
            (b']', _, _) => (Tok::RBracket, 1),
            (b'(', _, _) => (Tok::LParen, 1),
            (b')', _, _) => (Tok::RParen, 1),
            (b'{', _, _) => (Tok::LBrace, 1),
            (b'}', _, _) => (Tok::RBrace, 1),
            (b',', _, _) => (Tok::Comma, 1),
            (b':', _, _) => (Tok::Colon, 1),
            (b'=', _, _) => (Tok::Assign, 1),
            (b'<', _, _) => (Tok::Lt, 1),
            (b'>', _, _) => (Tok::Gt, 1),
            (b'+', _, _) => (Tok::Plus, 1),
            (b'-', _, _) => (Tok::Minus, 1),
            (b'*', _, _) => (Tok::Star, 1),
            (b'/', _, _) => (Tok::Slash, 1),
            (b'%', _, _) => (Tok::Percent, 1),
            (b'!', _, _) => (Tok::Bang, 1),
            (b'&', _, _) => (Tok::Amp, 1),
            _ => {
                let c = src[i..].chars().next().unwrap();
                return Err(Diag::error("K0101", span, format!("unexpected character '{c}'")));
            }
        };
        i += n;
        col += n as u32;
        out.push(Token { tok, span });
    }
    out.push(Token { tok: Tok::Eof, span: Span { line, col, file } });
    Ok(out)
}
