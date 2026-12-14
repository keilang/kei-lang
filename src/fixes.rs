//! Repair suggestions for diagnostics (roadmap D2, ADR 0026).
//!
//! A fix is a small, local edit of the source that removes the error it is
//! attached to, such as `let mut x` to `var x`, `x += 1` to `x = x + 1`, or a
//! misspelled name to the one name it is closest to. Many of them undo
//! habits from other languages that an AI (or a person) brings along.
//! `kei fix` applies them; `--json` shows them under `fix`.
//!
//! Every fix is checked afterwards: `kei fix` keeps a file only if the
//! program loads with fewer errors than before. A fix never touches a
//! contract (`requires`/`ensures`), so it cannot weaken what is proved: the
//! `decreases` it may add is itself checked by the prover.

use crate::diag::Diag;
use serde::Serialize;

/// Replace the text from (`line`, `col`) up to, not including,
/// (`end_line`, `end_col`) with `text`. Lines and columns count from 1, in
/// characters.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Edit {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fix {
    /// What the fix does, e.g. "replace `let mut` with `var`".
    pub description: String,
    pub edits: Vec<Edit>,
}

fn edit(line: usize, col: usize, end_col: usize, text: impl Into<String>) -> Edit {
    Edit { line: line as u32, col: col as u32, end_line: line as u32, end_col: end_col as u32, text: text.into() }
}

fn fix(description: impl Into<String>, edits: Vec<Edit>) -> Option<Fix> {
    Some(Fix { description: description.into(), edits })
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The identifier covering 1-based column `col` of `line`: (start, end) as
/// 1-based columns, end exclusive, and the word.
fn word_at(line: &str, col: usize) -> Option<(usize, usize, String)> {
    let cs: Vec<char> = line.chars().collect();
    let i = col.checked_sub(1)?;
    if i >= cs.len() || !is_ident_char(cs[i]) {
        return None;
    }
    let mut s = i;
    while s > 0 && is_ident_char(cs[s - 1]) {
        s -= 1;
    }
    let mut e = i;
    while e < cs.len() && is_ident_char(cs[e]) {
        e += 1;
    }
    Some((s + 1, e + 1, cs[s..e].iter().collect()))
}

/// 1-based columns of every whole-word occurrence of `w` in `line`.
fn word_cols(line: &str, w: &str) -> Vec<usize> {
    let cs: Vec<char> = line.chars().collect();
    let wc: Vec<char> = w.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + wc.len() <= cs.len() {
        if cs[i..i + wc.len()] == wc[..]
            && (i == 0 || !is_ident_char(cs[i - 1]))
            && (i + wc.len() == cs.len() || !is_ident_char(cs[i + wc.len()]))
        {
            out.push(i + 1);
            i += wc.len();
        } else {
            i += 1;
        }
    }
    out
}

fn indent_of(line: &str) -> String {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// The name between the first pair of backticks in a message.
fn quoted(msg: &str) -> Option<&str> {
    let a = msg.find('`')? + 1;
    let b = msg[a..].find('`')? + a;
    Some(&msg[a..b])
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The single closest candidate to `w`: case-insensitively equal, or within
/// edit distance 2 (1 for short names). None when two are equally close.
fn closest<'a>(w: &str, candidates: impl Iterator<Item = &'a str>) -> Option<String> {
    let limit = if char_len(w) <= 4 { 1 } else { 2 };
    let mut best: Option<(usize, String)> = None;
    let mut tie = false;
    for c in candidates {
        if c == w {
            continue;
        }
        let d = if c.eq_ignore_ascii_case(w) { 0 } else { edit_distance(w, c) };
        if d > limit {
            continue;
        }
        match &best {
            Some((bd, bc)) if d == *bd && bc != c => tie = true,
            Some((bd, _)) if d >= *bd => {}
            _ => {
                best = Some((d, c.to_string()));
                tie = false;
            }
        }
    }
    if tie {
        None
    } else {
        best.map(|b| b.1)
    }
}

const KEYWORDS: &[&str] = &[
    "fn",
    "let",
    "var",
    "if",
    "else",
    "while",
    "return",
    "requires",
    "ensures",
    "invariant",
    "decreases",
    "forall",
    "exists",
    "in",
    "match",
    "struct",
    "enum",
    "type",
    "where",
    "import",
    "pub",
    "spec",
    "property",
    "extern",
    "inout",
    "old",
    "result",
    "self",
    "is",
    "true",
    "false",
];

const BUILTIN_FNS: &[&str] = &["len", "println", "print", "to_str", "push", "array", "substr", "char_at", "assert"];

const BUILTIN_TYPES: &[&str] = &["Int", "Bool", "Str", "Byte", "U16", "U32", "I32", "U64", "Io", "Option", "Result"];

/// Every identifier in the source, once.
fn identifiers(src: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut prev = ' ';
    for c in src.chars().chain(std::iter::once(' ')) {
        if in_str {
            if c == '"' && prev != '\\' {
                in_str = false;
            }
            prev = c;
            continue;
        }
        if c == '"' {
            in_str = true;
        }
        if is_ident_char(c) {
            cur.push(c);
        } else if !cur.is_empty() {
            if !cur.chars().next().unwrap().is_ascii_digit() && !out.contains(&cur) && !KEYWORDS.contains(&cur.as_str()) {
                out.push(cur.clone());
            }
            cur.clear();
        }
        prev = c;
    }
    out
}

/// Names declared after `kw ` (e.g. every `fn NAME`).
fn declared_after(src: &str, kw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        for c in word_cols(line, kw) {
            let rest: String = line.chars().skip(c - 1 + char_len(kw)).collect();
            let name: String = rest.trim_start().chars().take_while(|c| is_ident_char(*c)).collect();
            if !name.is_empty() {
                out.push(name);
            }
        }
    }
    out
}

/// Type names from other languages, and what Kei calls them.
fn foreign_type(w: &str) -> Option<&'static str> {
    Some(match w {
        "i64" | "isize" | "usize" | "u64" | "int" | "int64" | "long" | "integer" | "Integer" | "number" | "Number" => "Int",
        "i32" | "int32" => "I32",
        "u32" | "uint32" => "U32",
        "u16" | "uint16" => "U16",
        "u8" | "uint8" | "byte" => "Byte",
        "bool" | "boolean" | "Boolean" => "Bool",
        "String" | "string" | "str" => "Str",
        _ => return None,
    })
}

/// Index (0-based) of the line where the function enclosing line `l`
/// (0-based) starts.
fn enclosing_fn(lines: &[&str], l: usize) -> Option<usize> {
    (0..=l.min(lines.len().saturating_sub(1))).rev().find(|&i| {
        let t = lines[i].trim_start();
        t.starts_with("fn ") || t.starts_with("pub fn ")
    })
}

/// The signature of the function starting at line `f` up to its body's `{`:
/// (text, index of the line holding the body's opening `{`).
fn signature(lines: &[&str], f: usize) -> (String, usize) {
    let mut s = String::new();
    for (i, line) in lines.iter().enumerate().skip(f) {
        s.push_str(line);
        s.push('\n');
        if line.trim_end().ends_with('{') {
            return (s, i);
        }
    }
    (s, lines.len().saturating_sub(1))
}

/// Parameters `(name, type)` of a signature such as `fn f(a: Int, io: Io)`.
fn params(sig: &str) -> Vec<(String, String)> {
    let Some(open) = sig.find('(') else { return Vec::new() };
    let mut depth = 0;
    let mut close = open;
    for (i, c) in sig[open..].char_indices() {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => {
                depth -= 1;
                if depth == 0 {
                    close = open + i;
                    break;
                }
            }
            _ => {}
        }
    }
    sig[open + 1..close]
        .split(',')
        .filter_map(|p| {
            let (n, t) = p.split_once(':')?;
            let n = n.trim().trim_start_matches("inout ").trim();
            Some((n.to_string(), t.trim().to_string()))
        })
        .collect()
}

/// A `decreases` clause inserted on its own line before the `{` that opens
/// the body at line `brace` (0-based), indented one step deeper than
/// `base_indent`. When the `{` ends a longer line, it moves to a line of its
/// own.
fn insert_before_brace(lines: &[&str], brace: usize, base_indent: &str, clause: &str) -> Vec<Edit> {
    let line = lines[brace];
    let inner = format!("{base_indent}    ");
    if line.trim() == "{" {
        return vec![edit(brace + 1, 1, 1, format!("{inner}{clause}\n"))];
    }
    let trimmed_end = line.trim_end();
    let open = char_len(trimmed_end); // column of the `{`
    let before = &trimmed_end[..trimmed_end.len() - 1];
    let keep = char_len(before.trim_end());
    vec![edit(brace + 1, keep + 1, open + 1, format!("\n{inner}{clause}\n{base_indent}{{"))]
}

/// A termination measure for a loop condition `a < b`, `a <= b`, `a > b`,
/// `a >= b`, where both sides are simple terms.
fn measure(cond: &str) -> Option<String> {
    let simple = |t: &str| {
        let t = t.trim();
        !t.is_empty() && t.chars().all(|c| is_ident_char(c) || "().".contains(c))
    };
    for (op, f) in [
        ("<=", (|a: &str, b: &str| format!("{b} - {a} + 1")) as fn(&str, &str) -> String),
        (">=", |a, b| format!("{a} - {b} + 1")),
        ("<", |a, b| format!("{b} - {a}")),
        (">", |a, b| format!("{a} - {b}")),
    ] {
        if let Some((a, b)) = cond.split_once(op) {
            if simple(a) && simple(b) && !b.starts_with('=') {
                let (a, b) = (a.trim(), b.trim());
                return Some(if b == "0" && (op == ">") { a.to_string() } else { f(a, b) });
            }
        }
    }
    None
}

/// A fix for `d`, given the source of its file.
/// `u64_lt(a, b)` (`u64_le`) to `a < b` (`a <= b`): the comparisons were
/// removed once the operators compared `U64` values (ADR 0052). A call
/// after `!` keeps parentheses, since `!a < b` would read differently.
fn removed_u64_compare(d: &Diag, line: &str, l: usize) -> Option<Fix> {
    let name = quoted(&d.message)?;
    let op = if name == "u64_lt" { "<" } else { "<=" };
    let cs: Vec<char> = line.chars().collect();
    let start = word_cols(line, name).into_iter().next()?;
    let open = start - 1 + name.chars().count();
    if cs.get(open) != Some(&'(') {
        return None;
    }
    // the two arguments: split at the top-level comma, up to the matching `)`
    let (mut depth, mut comma, mut close) = (0i32, None, None);
    let mut in_str = false;
    for (i, &c) in cs.iter().enumerate().skip(open) {
        match c {
            '"' => in_str = !in_str,
            _ if in_str => {}
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            ',' if depth == 1 => comma = Some(i),
            _ => {}
        }
    }
    let (comma, close) = (comma?, close?);
    let a: String = cs[open + 1..comma].iter().collect();
    let b: String = cs[comma + 1..close].iter().collect();
    let negated = cs[..start - 1].iter().rev().find(|c| !c.is_whitespace()) == Some(&'!');
    let text = format!("{} {op} {}", a.trim(), b.trim());
    let text = if negated { format!("({text})") } else { text };
    fix(format!("replace `{name}(a, b)` with `a {op} b`"), vec![edit(l + 1, start, close + 2, text)])
}

pub fn suggest(d: &Diag, src: &str) -> Option<Fix> {
    let lines: Vec<&str> = src.lines().collect();
    let l = (d.line as usize).checked_sub(1)?;
    let line = *lines.get(l)?;
    let col = d.col as usize;
    let at = |c: usize| line.chars().nth(c.wrapping_sub(1));
    match d.code {
        // `;` ends no statement in Kei
        "K0101" if at(col) == Some(';') => {
            fix("remove the `;` (Kei statements end at the line break)", vec![edit(l + 1, col, col + 1, "")])
        }
        // the NUL byte spelled as in other languages
        "K0101" if at(col) == Some('\\') => {
            let rest: String = line.chars().skip(col - 1).collect();
            let n = ["\\x00", "\\u0000", "\\u{0}"].iter().find(|e| rest.starts_with(**e))?.chars().count();
            fix("write the NUL byte as `\\0`", vec![edit(l + 1, col, col + n, "\\0")])
        }
        "K0110" => syntax(d, &lines, l, col),
        "K0201" if d.message.contains(" was removed: compare `U64` values") => removed_u64_compare(d, line, l),
        "K0201" => unknown_name(d, src, &lines, l, col),
        "K0202" => types(d, &lines, l, col),
        "K0203" => {
            let name = quoted(&d.message)?;
            let f = enclosing_fn(&lines, l)?;
            let decl = (f..l).rev().find(|&i| {
                word_cols(lines[i], "let").iter().any(|&c| {
                    let rest: String = lines[i].chars().skip(c + 3).collect();
                    rest.trim_start().starts_with(name)
                        && rest.trim_start()[name.len()..].chars().next().is_none_or(|ch| !is_ident_char(ch))
                })
            })?;
            let c = word_cols(lines[decl], "let")[0];
            fix(format!("declare `{name}` with `var` so it can be assigned"), vec![edit(decl + 1, c, c + 3, "var")])
        }
        "K0204" if line.chars().skip(col - 1).collect::<String>().starts_with("println(") => println_io(&lines, l, col),
        "K0210" => {
            let t = line.trim_start();
            let rest = t.strip_prefix("while ")?;
            let cond = rest.trim_end().trim_end_matches('{').trim();
            let m = measure(cond)?;
            let brace = (l..lines.len()).find(|&i| lines[i].trim_end().ends_with('{'))?;
            fix(
                format!("add `decreases {m}` (the prover checks that it shrinks)"),
                insert_before_brace(&lines, brace, &indent_of(line), &format!("decreases {m}")),
            )
        }
        "K0215" => {
            let (sig, brace) = signature(&lines, l);
            let (p, _) = params(&sig).into_iter().find(|(_, t)| t == "Int" || t == "Nat")?;
            fix(
                format!("add `decreases {p}` (the prover checks that it shrinks)"),
                insert_before_brace(&lines, brace, &indent_of(line), &format!("decreases {p}")),
            )
        }
        "K0223" => {
            fix("remove the unused import", vec![Edit { line: d.line, col: 1, end_line: d.line + 1, end_col: 1, text: String::new() }])
        }
        _ => None,
    }
}

fn syntax(d: &Diag, lines: &[&str], l: usize, col: usize) -> Option<Fix> {
    let line = lines[l];
    let t = line.trim_start();
    let ind = indent_of(line);
    let n = l + 1;
    let whole = |text: String| vec![edit(n, 1, char_len(line) + 1, text)];
    // `let mut x` (Rust)
    if let Some(c) = word_cols(line, "let").first() {
        let rest: String = line.chars().skip(c + 2).collect();
        if rest.trim_start().starts_with("mut ") {
            let skip = char_len(&rest) - char_len(rest.trim_start()) + 4;
            return fix("replace `let mut` with `var`", vec![edit(n, *c, c + 3 + skip, "var ")]);
        }
    }
    // `x += e`, `x -= e`, ... and `x++`, `x--`
    let target: String = t.chars().take_while(|c| is_ident_char(*c) || "[].".contains(*c)).collect();
    if !target.is_empty() {
        let rest = t[target.len()..].trim_start();
        for op in ["+", "-", "*", "/", "%"] {
            if let Some(rhs) = rest.strip_prefix(&format!("{op}=")) {
                let rhs = rhs.trim();
                if rhs.is_empty() {
                    break;
                }
                let simple = rhs.chars().all(|c| is_ident_char(c) || "().[]".contains(c));
                let rhs = if simple || op == "+" && !rhs.contains(['-', '*', '/', '%', '<', '>', '=', '&', '|']) {
                    rhs.to_string()
                } else {
                    format!("({rhs})")
                };
                return fix(
                    format!("write `{target} {op}= ...` as `{target} = {target} {op} ...`"),
                    whole(format!("{ind}{target} = {target} {op} {rhs}")),
                );
            }
        }
        for (op, s) in [("++", "+"), ("--", "-")] {
            if rest.trim_end() == op {
                return fix(
                    format!("write `{target}{op}` as `{target} = {target} {s} 1`"),
                    whole(format!("{ind}{target} = {target} {s} 1")),
                );
            }
        }
    }
    // `xs.len()` (method call)
    if let Some(p) = line.find(".len()") {
        let before = &line[..p];
        let start = before.rfind(|c: char| !(is_ident_char(c) || c == '.')).map(|i| i + 1).unwrap_or(0);
        let recv = &line[start..p];
        if !recv.is_empty() {
            let c = char_len(&line[..start]) + 1;
            return fix(format!("write `{recv}.len()` as `len({recv})`"), vec![edit(n, c, c + char_len(recv) + 6, format!("len({recv})"))]);
        }
    }
    // `if x = 1` (assignment in a condition)
    if (t.starts_with("if ") || t.starts_with("while ")) && d.message.contains("found `=`") {
        let cs: Vec<char> = line.chars().collect();
        if cs.get(col - 1) == Some(&'=') && cs.get(col) != Some(&'=') {
            return fix("compare with `==`", vec![edit(n, col, col + 1, "==")]);
        }
    }
    // `func f`, `def f`, `function f` at the top level
    if let Some(w) = ["func", "def", "function", "fun"].iter().find(|w| t.starts_with(&format!("{w} "))) {
        let c = char_len(&ind) + 1;
        return fix(format!("write `{w}` as `fn`"), vec![edit(n, c, c + char_len(w), "fn")]);
    }
    None
}

fn unknown_name(d: &Diag, src: &str, lines: &[&str], l: usize, col: usize) -> Option<Fix> {
    let line = lines[l];
    let w = quoted(&d.message)?;
    let n = l + 1;
    // the edit replaces the word at the diagnostic's column, or every
    // occurrence on the line when the column points elsewhere (a function
    // signature reports its return type at column 1)
    let replace_all = |to: &str| -> Vec<Edit> {
        match word_at(line, col) {
            Some((s, e, word)) if word == w => vec![edit(n, s, e, to)],
            _ => word_cols(line, w).into_iter().map(|c| edit(n, c, c + char_len(w), to)).collect(),
        }
    };
    let edits_or_none = |e: Vec<Edit>| if e.is_empty() { None } else { Some(e) };
    if d.message.starts_with("unknown type") {
        if let Some(k) = foreign_type(w) {
            return fix(format!("Kei calls `{w}` `{k}`"), edits_or_none(replace_all(k))?);
        }
        let mut cands: Vec<String> = BUILTIN_TYPES.iter().map(|s| s.to_string()).collect();
        for kw in ["struct", "enum", "type"] {
            cands.extend(declared_after(src, kw));
        }
        let to = closest(w, cands.iter().map(String::as_str))?;
        return fix(format!("did you mean `{to}`?"), edits_or_none(replace_all(&to))?);
    }
    if d.message.starts_with("unknown variable") {
        if let Some(op) = match w {
            "and" => Some("&&"),
            "or" => Some("||"),
            _ => None,
        } {
            return fix(format!("write `{w}` as `{op}`"), edits_or_none(replace_all(op))?);
        }
        if w == "not" {
            let (s, e, _) = word_at(line, col)?;
            let after = line.chars().nth(e - 1);
            let end = if after == Some(' ') { e + 1 } else { e };
            return fix("write `not` as `!`", vec![edit(n, s, end, "!")]);
        }
        let ids = identifiers(src);
        let mut cands: Vec<&str> = vec!["true", "false"];
        cands.extend(ids.iter().map(String::as_str));
        let to = closest(w, cands.into_iter())?;
        return fix(format!("did you mean `{to}`?"), edits_or_none(replace_all(&to))?);
    }
    if d.message.starts_with("unknown function") {
        let fns = declared_after(src, "fn");
        let mut cands: Vec<&str> = BUILTIN_FNS.to_vec();
        cands.extend(fns.iter().map(String::as_str));
        let to = closest(w, cands.into_iter())?;
        return fix(format!("did you mean `{to}`?"), edits_or_none(replace_all(&to))?);
    }
    None
}

fn types(d: &Diag, lines: &[&str], l: usize, col: usize) -> Option<Fix> {
    let line = lines[l];
    let n = l + 1;
    // `"a" + n`: numbers are converted explicitly
    if d.message.starts_with("cannot concatenate Str with Int") || d.message.starts_with("cannot concatenate Int with Str") {
        let (s, e, w) = word_at(line, col)?;
        return fix(format!("convert `{w}` with `to_str`"), vec![edit(n, s, e, format!("to_str({w})"))]);
    }
    // a final expression without `return` (Rust)
    if d.message.starts_with("only calls can be used as statements") {
        let t = line.trim_start();
        let first = char_len(line) - char_len(t) + 1;
        let _ = col;
        if t.starts_with("return") {
            return None;
        }
        let next = (l + 1..lines.len()).find(|&i| !lines[i].trim().is_empty())?;
        if lines[next].trim() != "}" || char_len(&indent_of(lines[next])) >= char_len(&indent_of(line)) {
            return None;
        }
        let f = enclosing_fn(lines, l)?;
        let (sig, brace) = signature(lines, f);
        // the statement is the last one of the function's own body
        if !sig.contains("->") || char_len(&indent_of(lines[next])) != char_len(&indent_of(lines[f])) || brace >= l {
            return None;
        }
        return fix("return the final expression with `return`", vec![edit(n, first, first, "return ")]);
    }
    None
}

/// `println(x)` without the `Io` capability: pass the enclosing function's
/// `Io` parameter, adding `io: Io` to a parameterless `main`.
fn println_io(lines: &[&str], l: usize, col: usize) -> Option<Fix> {
    let f = enclosing_fn(lines, l)?;
    let (sig, _) = signature(lines, f);
    let at = edit(l + 1, col + 8, col + 8, "");
    if let Some((io, _)) = params(&sig).into_iter().find(|(_, t)| t == "Io") {
        return fix(format!("pass `{io}` (the `Io` capability) as the first argument"), vec![Edit { text: format!("{io}, "), ..at }]);
    }
    let fl = lines[f];
    let p = fl.find("fn main()")?;
    let c = char_len(&fl[..p]) + 8; // column of `(`
    fix(
        "let `main` receive the `Io` capability and pass it to `println`",
        vec![edit(f + 1, c + 1, c + 1, "io: Io"), Edit { text: "io, ".into(), ..at }],
    )
}

/// Apply `edits` to `src` (edits must not overlap). Returns None when an edit
/// is out of range.
pub fn apply(src: &str, edits: &[Edit]) -> Option<String> {
    // byte offset of (line, col)
    let offset = |line: u32, col: u32| -> Option<usize> {
        let mut off = 0usize;
        let mut cur = 1u32;
        let bytes = src.as_bytes();
        while cur < line {
            let nl = src[off..].find('\n')?;
            off += nl + 1;
            cur += 1;
        }
        let line_end = src[off..].find('\n').map(|i| off + i).unwrap_or(bytes.len());
        let mut c = 1u32;
        let mut o = off;
        for (i, ch) in src[off..line_end].char_indices() {
            if c == col {
                return Some(off + i);
            }
            c += 1;
            o = off + i + ch.len_utf8();
        }
        if c == col {
            Some(o.max(off).min(line_end))
        } else if col == 1 {
            Some(off)
        } else {
            None
        }
    };
    let mut spans: Vec<(usize, usize, &str)> = Vec::new();
    for e in edits {
        let s = offset(e.line, e.col)?;
        let t = if e.end_line as usize == src.lines().count() + 1 && e.end_col == 1 { src.len() } else { offset(e.end_line, e.end_col)? };
        if t < s {
            return None;
        }
        spans.push((s, t, e.text.as_str()));
    }
    spans.sort_by_key(|x| std::cmp::Reverse(x.0));
    for w in spans.windows(2) {
        if w[1].1 > w[0].0 {
            return None;
        }
    }
    let mut out = src.to_string();
    for (s, t, text) in spans {
        out.replace_range(s..t, text);
    }
    Some(out)
}
