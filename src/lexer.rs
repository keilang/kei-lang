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

/// One token per line, `line:col kind`, for comparing lexers (`kei tokens`).
pub fn dump(toks: &[Token]) -> String {
    let mut o = String::new();
    for t in toks {
        let k = match &t.tok {
            Tok::Ident(s) => format!("ident {s}"),
            Tok::Int(v) => format!("int {v}"),
            Tok::Str(s) => {
                let mut e = String::from("str \"");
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
            Tok::Eof => "eof".into(),
            other => format!("sym {}", crate::parser::tok_text(other)),
        };
        o.push_str(&format!("{}:{} {k}\n", t.span.line, t.span.col));
    }
    o
}

pub fn lex(src: &str, file: u16) -> Result<Vec<Token>, Diag> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut out = Vec::new();
    macro_rules! adv {
        () => {{
            if chars[i] == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
        }};
    }
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            adv!();
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                adv!();
            }
            continue;
        }
        let span = Span { line, col, file };
        if c.is_ascii_alphabetic() || c == '_' {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                s.push(chars[i]);
                adv!();
            }
            let tok = match s.as_str() {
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
                _ => Tok::Ident(s),
            };
            out.push(Token { tok, span });
            continue;
        }
        if c.is_ascii_digit() {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
                if chars[i] != '_' {
                    s.push(chars[i]);
                }
                adv!();
            }
            // Allow 9223372036854775808 only as operand of unary minus: parse as i128 and check later.
            let v: i128 = s.parse().map_err(|_| Diag::error("K0102", span, "integer literal too large"))?;
            if v > i64::MAX as i128 + 1 {
                return Err(Diag::error("K0102", span, "integer literal does not fit in Int (64-bit)"));
            }
            // Encode MIN magnitude specially: parser handles `-9223372036854775808`.
            let v = if v == i64::MAX as i128 + 1 { i64::MIN } else { v as i64 };
            out.push(Token { tok: Tok::Int(v), span });
            continue;
        }
        // character literal: an ASCII byte as an Int, e.g. 'a' == 97
        if c == '\'' {
            let (val, n) = match (chars.get(i + 1), chars.get(i + 2), chars.get(i + 3)) {
                (Some('\\'), Some(e), Some('\'')) => {
                    let v = match e {
                        'n' => 10,
                        't' => 9,
                        'r' => 13,
                        '0' => 0,
                        '\\' => 92,
                        '\'' => 39,
                        '"' => 34,
                        _ => return Err(Diag::error("K0101", span, format!("unknown escape `\\{e}` in character literal"))),
                    };
                    (v, 4)
                }
                (Some(ch), Some('\''), _) if ch.is_ascii() && *ch != '\\' => (*ch as i64, 3),
                _ => return Err(Diag::error("K0101", span, "a character literal must be one ASCII character, e.g. 'a' or '\\n'")),
            };
            for _ in 0..n {
                adv!();
            }
            out.push(Token { tok: Tok::Int(val), span });
            continue;
        }
        if c == '"' {
            adv!();
            let mut s = String::new();
            loop {
                if i >= chars.len() {
                    return Err(Diag::error("K0103", span, "unterminated string literal"));
                }
                let ch = chars[i];
                if ch == '"' {
                    adv!();
                    break;
                }
                if ch == '\\' && i + 1 < chars.len() {
                    adv!();
                    let e = chars[i];
                    s.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        '0' => '\0',
                        '"' => '"',
                        '\\' => '\\',
                        other => other,
                    });
                    adv!();
                    continue;
                }
                s.push(ch);
                adv!();
            }
            out.push(Token { tok: Tok::Str(s), span });
            continue;
        }
        let two = if i + 1 < chars.len() { Some(chars[i + 1]) } else { None };
        let three = if i + 2 < chars.len() { Some(chars[i + 2]) } else { None };
        let (tok, n) = match (c, two, three) {
            ('=', Some('='), Some('>')) => (Tok::Implies, 3),
            ('-', Some('>'), _) => (Tok::Arrow, 2),
            ('=', Some('>'), _) => (Tok::FatArrow, 2),
            ('=', Some('='), _) => (Tok::EqEq, 2),
            ('!', Some('='), _) => (Tok::NotEq, 2),
            ('<', Some('='), _) => (Tok::Le, 2),
            ('>', Some('='), _) => (Tok::Ge, 2),
            ('&', Some('&'), _) => (Tok::AndAnd, 2),
            ('|', Some('|'), _) => (Tok::OrOr, 2),
            ('.', Some('.'), _) => (Tok::DotDot, 2),
            ('.', _, _) => (Tok::Dot, 1),
            ('[', _, _) => (Tok::LBracket, 1),
            (']', _, _) => (Tok::RBracket, 1),
            ('(', _, _) => (Tok::LParen, 1),
            (')', _, _) => (Tok::RParen, 1),
            ('{', _, _) => (Tok::LBrace, 1),
            ('}', _, _) => (Tok::RBrace, 1),
            (',', _, _) => (Tok::Comma, 1),
            (':', _, _) => (Tok::Colon, 1),
            ('=', _, _) => (Tok::Assign, 1),
            ('<', _, _) => (Tok::Lt, 1),
            ('>', _, _) => (Tok::Gt, 1),
            ('+', _, _) => (Tok::Plus, 1),
            ('-', _, _) => (Tok::Minus, 1),
            ('*', _, _) => (Tok::Star, 1),
            ('/', _, _) => (Tok::Slash, 1),
            ('%', _, _) => (Tok::Percent, 1),
            ('!', _, _) => (Tok::Bang, 1),
            ('&', _, _) => (Tok::Amp, 1),
            _ => return Err(Diag::error("K0101", span, format!("unexpected character '{c}'"))),
        };
        for _ in 0..n {
            adv!();
        }
        out.push(Token { tok, span });
    }
    out.push(Token { tok: Tok::Eof, span: Span { line, col, file } });
    Ok(out)
}
