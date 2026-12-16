//! `kei lsp`: a Language Server Protocol server over stdio (roadmap D3).
//!
//! The editor shows what the command line shows. Opening or saving a file
//! runs `kei verify` on its package (with the proof cache, so only changed
//! functions are proved again) and publishes every diagnostic: type errors,
//! failed proofs with their counterexamples, and whether running a
//! counterexample reproduced the failure. On top of that:
//!
//! - hover over a function, type, struct or enum shows its declaration, and
//!   for a function its proof status from the last save;
//! - go to definition jumps to functions, types, structs, enums and variants,
//!   in this package or an imported one, and to local bindings (parameters,
//!   `let`, `var`, `forall`/`exists`);
//! - the fixes of `kei fix` (roadmap D2) are offered as quick fixes.
//!
//! Analysis reads the files on disk, so results follow saves, not keystrokes:
//! a half-typed line is never verified. A file inside a module (a directory
//! below a `kei.mod`) is analyzed with its whole package directory; any other
//! file is analyzed on its own, as `kei verify FILE` would.

use crate::ast::{FnKind, Program};
use crate::diag::Diag;
use crate::fixes::Fix;
use crate::verify;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

/// A declaration that hover and go to definition can find.
struct Sym {
    /// As the loader names it: `f` in this package, `std/encoding.decode` in
    /// another; generic instances are folded into their template's name.
    name: String,
    kind: &'static str,
    file: PathBuf,
    line: u32,
    col: u32,
}

/// The proof status of a function, summed over its generic instances.
#[derive(Default)]
struct Status {
    proved: usize,
    obligations: usize,
    failed: bool,
    unknown: bool,
    property: bool,
}

/// What the last analysis of a target found.
#[derive(Default)]
struct Analysis {
    syms: Vec<Sym>,
    status: HashMap<String, Status>,
    /// Files that got diagnostics, to clear them on the next run.
    published: HashSet<PathBuf>,
    /// The quick fixes of each file: (diagnostic, LSP diagnostic JSON).
    fixes: HashMap<PathBuf, Vec<(Fix, Value)>>,
}

type Out = Arc<Mutex<std::io::Stdout>>;
type Results = Arc<Mutex<HashMap<PathBuf, Analysis>>>;

pub fn serve() -> i32 {
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
    let results: Results = Arc::new(Mutex::new(HashMap::new()));
    let (tx, rx) = mpsc::channel::<PathBuf>();
    {
        let (out, results) = (out.clone(), results.clone());
        std::thread::spawn(move || worker(rx, out, results));
    }
    // the text of each open document, for the word under the cursor
    let mut docs: HashMap<PathBuf, String> = HashMap::new();
    let mut shutdown = false;
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    while let Some(msg) = read_message(&mut input) {
        let method = msg["method"].as_str().unwrap_or("");
        let params = &msg["params"];
        let doc_path = params["textDocument"]["uri"].as_str().and_then(uri_to_path);
        match method {
            "initialize" => reply(
                &out,
                &msg,
                json!({
                    "capabilities": {
                        "textDocumentSync": {"openClose": true, "change": 1, "save": {"includeText": false}},
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "codeActionProvider": {"codeActionKinds": ["quickfix"]},
                    },
                    "serverInfo": {"name": "kei", "version": env!("CARGO_PKG_VERSION")},
                }),
            ),
            "shutdown" => {
                shutdown = true;
                reply(&out, &msg, Value::Null);
            }
            "exit" => return if shutdown { 0 } else { 1 },
            "textDocument/didOpen" => {
                if let Some(p) = doc_path {
                    docs.insert(p.clone(), params["textDocument"]["text"].as_str().unwrap_or("").to_string());
                    let _ = tx.send(target_of(&p));
                }
            }
            "textDocument/didChange" => {
                if let (Some(p), Some(t)) = (doc_path, params["contentChanges"].as_array().and_then(|c| c.last())) {
                    docs.insert(p, t["text"].as_str().unwrap_or("").to_string());
                }
            }
            "textDocument/didSave" => {
                if let Some(p) = doc_path {
                    let _ = tx.send(target_of(&p));
                }
            }
            "textDocument/didClose" => {
                if let Some(p) = doc_path {
                    docs.remove(&p);
                }
            }
            "textDocument/hover" | "textDocument/definition" | "textDocument/codeAction" => {
                let r = match doc_path {
                    Some(p) => {
                        let text = docs.get(&p).cloned().or_else(|| std::fs::read_to_string(&p).ok()).unwrap_or_default();
                        let results = results.lock().unwrap();
                        let a = results.get(&target_of(&p));
                        match method {
                            "textDocument/hover" => hover(a, &text, &params["position"]),
                            "textDocument/definition" => definition(a, &p, &text, &params["position"]),
                            _ => code_actions(a, &p, &params["range"]),
                        }
                    }
                    None => Value::Null,
                };
                reply(&out, &msg, r);
            }
            _ => {
                // an unknown request gets an error; unknown notifications are ignored
                if msg.get("id").is_some() {
                    send(
                        &out,
                        &json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": format!("unknown method `{method}`")}}),
                    );
                }
            }
        }
    }
    1
}

fn reply(out: &Out, msg: &Value, result: Value) {
    send(out, &json!({"jsonrpc": "2.0", "id": msg["id"], "result": result}));
}

fn send(out: &Out, v: &Value) {
    let body = v.to_string();
    let mut o = out.lock().unwrap();
    let _ = write!(o, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = o.flush();
}

/// One message: `Content-Length: N` headers, an empty line, N bytes of JSON.
/// A message that is not JSON reads as `null` and is ignored.
fn read_message(r: &mut impl BufRead) -> Option<Value> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse::<usize>().ok();
            }
        }
    }
    let mut buf = vec![0; len?];
    r.read_exact(&mut buf).ok()?;
    Some(serde_json::from_slice(&buf).unwrap_or(Value::Null))
}

/// What to analyze for a file: its package directory inside a module, the
/// file itself otherwise (a directory of single-file programs, such as
/// `examples/`, is not a package).
fn target_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(dir) if dir.ancestors().any(|a| a.join("kei.mod").is_file()) => dir.to_path_buf(),
        _ => file.to_path_buf(),
    }
}

/// Analyze the targets sent by the main loop, one at a time; targets that
/// pile up while one runs are analyzed once.
fn worker(rx: mpsc::Receiver<PathBuf>, out: Out, results: Results) {
    while let Ok(first) = rx.recv() {
        let mut todo = vec![first];
        while let Ok(t) = rx.try_recv() {
            if !todo.contains(&t) {
                todo.push(t);
            }
        }
        for target in todo {
            let (diags, files, fresh) = analyze(&target);
            let mut results = results.lock().unwrap();
            let a = results.entry(target.clone()).or_default();
            if let Some((syms, status)) = fresh {
                a.syms = syms;
                a.status = status;
            }
            publish(&out, a, diags, &files, &target);
        }
    }
}

type Fresh = Option<(Vec<Sym>, HashMap<String, Status>)>;

/// Load, type-check and verify a target. On a load or type error, `Fresh` is
/// `None` and the symbols of the last good run stay in use.
fn analyze(target: &Path) -> (Vec<Diag>, Vec<String>, Fresh) {
    let path = target.to_string_lossy().to_string();
    match crate::front::load_checked(&path) {
        Err((diags, files)) => (diags, files, None),
        Ok((prog, files)) => {
            // frozen contracts (roadmap X5) stop here, as on the command line
            let locked = crate::speclock::check(&path, &prog, &files);
            if !locked.is_empty() {
                return (locked, files, None);
            }
            let mut out = verify::verify(&verify::Source { path: &path, prog: &prog, files: &files }, crate::DEFAULT_TIMEOUT);
            // loop invariant candidates (roadmap X6) are left to `kei verify`:
            // the search can take seconds, and diagnostics must not wait on it
            crate::replay_counterexamples(Some(&path), &prog, &mut out.diags, &crate::Opts::default(), &[]);
            let mut status: HashMap<String, Status> = HashMap::new();
            for r in &out.reports {
                let s = status.entry(base_name(&r.name).to_string()).or_default();
                s.proved += r.proved;
                s.obligations += r.obligations;
                s.property |= r.kind == "property";
                match r.status {
                    verify::Status::Proved => {}
                    verify::Status::Failed => s.failed = true,
                    verify::Status::Unknown => s.unknown = true,
                }
            }
            let syms = symbols(&prog, &files);
            (out.diags, files, Some((syms, status)))
        }
    }
}

/// A generic instance `f<Int>` and a specialization `map@double` belong to
/// the declaration `f` / `map`.
fn base_name(n: &str) -> &str {
    let end = n.find(['<', '@']).unwrap_or(n.len());
    &n[..end]
}

fn absolute(f: &str) -> PathBuf {
    let p = PathBuf::from(f);
    let p = if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) };
    p.canonicalize().unwrap_or(p)
}

fn symbols(prog: &Program, files: &[String]) -> Vec<Sym> {
    let mut out: Vec<Sym> = Vec::new();
    let mut add = |name: &str, kind: &'static str, span: crate::diag::Span| {
        let Some(f) = files.get(span.file as usize) else { return };
        let file = absolute(f);
        let name = base_name(name).to_string();
        if span.line == 0 || !file.is_file() || out.iter().any(|s| s.name == name && s.file == file && s.line == span.line) {
            return;
        }
        out.push(Sym { name, kind, file, line: span.line, col: span.col });
    };
    for f in &prog.fns {
        let short = f.name.rsplit('.').next().unwrap_or(&f.name);
        if short.starts_with("lambda_") || crate::generated_eq(&f.name) {
            continue;
        }
        let kind = match f.kind {
            FnKind::Spec => "spec",
            FnKind::Lemma => "lemma",
            FnKind::Example => "example",
            FnKind::Property => "property",
            FnKind::Extern => "extern",
            FnKind::Function => "function",
        };
        add(&f.name, kind, f.span);
    }
    for s in &prog.structs {
        add(&s.name, "struct", s.span);
    }
    for e in &prog.enums {
        add(&e.name, "enum", e.span);
        for v in &e.variants {
            // variants have no position of their own: their enum's
            let prefix = e.name.rfind('.').map(|i| &e.name[..=i]).unwrap_or("");
            add(&format!("{prefix}{}", v.name), "variant", e.span);
        }
    }
    for t in &prog.types {
        add(&t.name, "type", t.span);
    }
    out
}

/// Find the declaration a word refers to: `name` in this package, or
/// `alias.name` in an imported one (`std/encoding.decode` for `encoding.decode`).
fn lookup<'a>(a: &'a Analysis, word: &str) -> Option<&'a Sym> {
    if word.contains('.') {
        let tail = format!("/{word}");
        return a.syms.iter().find(|s| s.name == word || s.name.ends_with(&tail));
    }
    a.syms.iter().find(|s| s.name == word)
}

// ---- positions ----------------------------------------------------------

/// LSP counts characters in UTF-16 code units; Kei counts characters.
fn utf16_col(line: &str, chars: usize) -> usize {
    line.chars().take(chars).map(char::len_utf16).sum()
}

fn char_index(line: &str, utf16: usize) -> usize {
    let mut n = 0;
    for (i, c) in line.chars().enumerate() {
        if n >= utf16 {
            return i;
        }
        n += c.len_utf16();
    }
    line.chars().count()
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The (possibly qualified) name under the cursor: on `decode` in
/// `encoding.decode` it is `encoding.decode`, on `encoding` just `encoding`.
fn word_at(text: &str, pos: &Value) -> Option<(usize, String)> {
    let l = pos["line"].as_u64()? as usize;
    let line: Vec<char> = text.lines().nth(l)?.chars().collect();
    let line_s: String = line.iter().collect();
    let mut s = char_index(&line_s, pos["character"].as_u64()? as usize);
    if s >= line.len() || !is_word(line[s]) {
        if s > 0 && is_word(line[s - 1]) {
            s -= 1;
        } else {
            return None;
        }
    }
    let mut e = s;
    while e < line.len() && is_word(line[e]) {
        e += 1;
    }
    while s > 0 && (is_word(line[s - 1]) || (line[s - 1] == '.' && s >= 2 && is_word(line[s - 2]))) {
        s -= 1;
    }
    let w: String = line[s..e].iter().collect();
    (!w.starts_with(|c: char| c.is_ascii_digit())).then_some((l, w))
}

fn range(line: u32, col: u32, end_col: u32) -> Value {
    json!({"start": {"line": line, "character": col}, "end": {"line": line, "character": end_col}})
}

/// The range of the word at a Kei position (1-based line and character).
fn word_range(src: Option<&str>, line: u32, col: u32) -> Value {
    if line == 0 {
        return range(0, 0, 0);
    }
    let text = src.and_then(|s| s.lines().nth(line as usize - 1)).unwrap_or("");
    let cs: Vec<char> = text.chars().collect();
    let start = (col.max(1) as usize - 1).min(cs.len());
    let mut end = start;
    while end < cs.len() && is_word(cs[end]) && is_word(cs[start]) {
        end += 1;
    }
    let end = end.max((start + 1).min(cs.len()));
    range(line - 1, utf16_col(text, start) as u32, utf16_col(text, end) as u32)
}

// ---- diagnostics --------------------------------------------------------

fn publish(out: &Out, a: &mut Analysis, mut diags: Vec<Diag>, files: &[String], target: &Path) {
    let mut by_file: HashMap<PathBuf, Vec<Value>> = HashMap::new();
    let mut fixes: HashMap<PathBuf, Vec<(Fix, Value)>> = HashMap::new();
    let mut sources: HashMap<PathBuf, Option<String>> = HashMap::new();
    for d in diags.iter_mut() {
        let Some(f) = files.get(d.file_id as usize).filter(|f| !f.is_empty()) else { continue };
        let file = absolute(f);
        let src = sources.entry(file.clone()).or_insert_with(|| std::fs::read_to_string(&file).ok());
        if d.fix.is_none() && d.severity == "error" {
            if let Some(s) = src.as_deref() {
                d.fix = crate::fixes::suggest(d, s);
            }
        }
        let mut message = d.message.clone();
        if let Some(cex) = d.counterexample.as_ref().filter(|c| !c.is_empty()) {
            let parts: Vec<String> = cex.iter().map(|(k, v)| format!("{k} = {v}")).collect();
            message.push_str(&format!("\ncounterexample: {}", parts.join(", ")));
        }
        if let Some(note) = d.replay.as_ref().and_then(|r| r["note"].as_str()) {
            message.push_str(&format!("\n{note}"));
        }
        if let Some(h) = &d.hint {
            message.push_str(&format!("\nhint: {h}"));
        }
        let diag = json!({
            "range": word_range(src.as_deref(), d.line, d.col),
            "severity": if d.severity == "error" { 1 } else { 2 },
            "code": d.code,
            "source": "kei",
            "message": message,
        });
        if let Some(fx) = &d.fix {
            fixes.entry(file.clone()).or_default().push((fx.clone(), diag.clone()));
        }
        by_file.entry(file).or_default().push(diag);
    }
    // the target's own files always get an answer, even an empty one, and
    // files that had diagnostics last time and have none now are cleared
    for f in files.iter().map(|f| absolute(f)).filter(|f| f.starts_with(target)).chain(a.published.iter().cloned()) {
        by_file.entry(f).or_default();
    }
    a.published = by_file.iter().filter(|(_, v)| !v.is_empty()).map(|(f, _)| f.clone()).collect();
    a.fixes = fixes;
    for (file, ds) in by_file {
        send(
            out,
            &json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": path_to_uri(&file), "diagnostics": ds}}),
        );
    }
}

// ---- hover, definition, quick fixes ---------------------------------------

/// The declaration's source lines: a function up to its body, a struct or an
/// enum up to its closing brace, a type alias on its line.
fn declaration(s: &Sym) -> String {
    let src = std::fs::read_to_string(&s.file).unwrap_or_default();
    let mut out = Vec::new();
    for l in src.lines().skip(s.line as usize - 1).take(16) {
        let t = l.trim_end();
        let is_fn = matches!(s.kind, "function" | "spec" | "property" | "lemma" | "example" | "extern");
        if is_fn && t.trim() == "{" {
            break;
        }
        if is_fn && t.ends_with('{') {
            out.push(t.trim_end_matches('{').trim_end().to_string());
            break;
        }
        out.push(t.to_string());
        // a one-line declaration, or the closing brace of a multi-line one
        if !is_fn && (s.kind == "type" || t.contains('}') || !t.contains('{') && out.len() == 1) {
            break;
        }
    }
    out.join("\n")
}

fn hover(a: Option<&Analysis>, text: &str, pos: &Value) -> Value {
    let Some(a) = a else { return Value::Null };
    let Some((_, word)) = word_at(text, pos) else { return Value::Null };
    let Some(s) = lookup(a, &word) else { return Value::Null };
    let mut md = format!("```kei\n{}\n```", declaration(s));
    let status = match s.kind {
        "spec" => "specification function: used only in contracts".to_string(),
        "extern" => "extern: implemented outside Kei and trusted, not proved".to_string(),
        "variant" => format!("variant of an enum declared at line {}", s.line),
        _ => match a.status.get(&s.name) {
            Some(st) => {
                let n = format!("{}/{} obligations", st.proved, st.obligations);
                if st.failed {
                    format!("**not proved** ({n}); see the diagnostics for the counterexample")
                } else if st.unknown {
                    format!("**not decided** by the solver ({n})")
                } else if st.property && st.proved < st.obligations {
                    format!("property **not proved** ({n}); `kei test` checks it")
                } else {
                    format!("**proved** ({n})")
                }
            }
            None => String::new(),
        },
    };
    if !status.is_empty() {
        md.push_str(&format!("\n\n{status}"));
    }
    json!({"contents": {"kind": "markdown", "value": md}})
}

fn location(file: &Path, line: u32, start: usize, end: usize, src: &str) -> Value {
    let l = src.lines().nth(line as usize).unwrap_or("");
    json!({"uri": path_to_uri(file), "range": range(line, utf16_col(l, start) as u32, utf16_col(l, end) as u32)})
}

fn definition(a: Option<&Analysis>, file: &Path, text: &str, pos: &Value) -> Value {
    let Some((l, word)) = word_at(text, pos) else { return Value::Null };
    // Kei has no shadowing, so a name is either local or declared at the top
    if !word.contains('.') {
        if let Some((bl, bc)) = local_binding(text, l, &word) {
            return location(file, bl as u32, bc, bc + word.chars().count(), text);
        }
    }
    let Some(s) = a.and_then(|a| lookup(a, &word)) else { return Value::Null };
    let src = std::fs::read_to_string(&s.file).unwrap_or_default();
    let line = s.line as usize - 1;
    let short = s.name.rsplit('.').next().unwrap_or(&s.name);
    // point at the name in the declaration line, after the keyword
    let cs: Vec<char> = src.lines().nth(line).unwrap_or("").chars().collect();
    let start = find_word(&cs, short, s.col as usize - 1).unwrap_or(s.col as usize - 1);
    location(&s.file, line as u32, start, start + short.chars().count(), &src)
}

/// The first whole-word occurrence of `w` in `cs` at or after `from`.
fn find_word(cs: &[char], w: &str, from: usize) -> Option<usize> {
    let wc: Vec<char> = w.chars().collect();
    (from..cs.len().saturating_sub(wc.len() - 1))
        .find(|&i| cs[i..i + wc.len()] == wc[..] && (i == 0 || !is_word(cs[i - 1])) && cs.get(i + wc.len()).is_none_or(|c| !is_word(*c)))
}

/// A binding of `name` in the function around line `l`: a parameter of its
/// signature, or `let`/`var`/`forall`/`exists` above the cursor.
fn local_binding(text: &str, l: usize, name: &str) -> Option<(usize, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    let is_decl = |t: &str| {
        let t = t.trim_start().trim_start_matches("pub ");
        t.starts_with("fn ") || t.starts_with("spec fn ") || t.starts_with("property ")
    };
    let start = (0..=l.min(lines.len().saturating_sub(1))).rev().find(|&i| is_decl(lines[i]))?;
    let mut in_sig = true;
    let mut found = None;
    for (i, line) in lines.iter().enumerate().take(l + 1).skip(start) {
        let cs: Vec<char> = line.chars().collect();
        let mut from = 0;
        while let Some(at) = find_word(&cs, name, from) {
            let before: String = cs[..at].iter().collect();
            let after: String = cs[at + name.chars().count()..].iter().collect();
            let b = before.trim_end();
            let binds = b.ends_with("let")
                || b.ends_with("var")
                || b.ends_with("forall")
                || b.ends_with("exists")
                || (in_sig && after.trim_start().starts_with(':') && (b.ends_with('(') || b.ends_with(',') || b.ends_with("inout")));
            if binds {
                found = Some((i, at));
            }
            from = at + 1;
        }
        if in_sig && line.trim_end().ends_with('{') {
            in_sig = false;
        }
    }
    found
}

fn code_actions(a: Option<&Analysis>, file: &Path, want: &Value) -> Value {
    let Some(fixes) = a.and_then(|a| a.fixes.get(file)) else { return json!([]) };
    let line_of = |v: &Value, k: &str| v[k]["line"].as_u64().unwrap_or(0);
    let (lo, hi) = (line_of(want, "start"), line_of(want, "end"));
    let src = std::fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<&str> = src.lines().collect();
    let pos = |line: u32, col: u32| {
        let t = lines.get(line as usize - 1).copied().unwrap_or("");
        json!({"line": line - 1, "character": utf16_col(t, col as usize - 1)})
    };
    let mut out = vec![];
    for (fx, diag) in fixes {
        let dl = diag["range"]["start"]["line"].as_u64().unwrap_or(0);
        if dl < lo || dl > hi {
            continue;
        }
        let edits: Vec<Value> = fx
            .edits
            .iter()
            .map(|e| json!({"range": {"start": pos(e.line, e.col), "end": pos(e.end_line, e.end_col)}, "newText": e.text}))
            .collect();
        out.push(json!({
            "title": fx.description,
            "kind": "quickfix",
            "diagnostics": [diag],
            "isPreferred": true,
            "edit": {"changes": {path_to_uri(file): edits}},
        }));
    }
    json!(out)
}

// ---- URIs ---------------------------------------------------------------

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let mut s = String::from_utf8(out).ok()?;
    // file:///C:/x on Windows
    if s.len() > 2 && s.as_bytes()[0] == b'/' && s.as_bytes()[2] == b':' {
        s.remove(0);
    }
    let p = PathBuf::from(s);
    Some(p.canonicalize().unwrap_or(p))
}

fn path_to_uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
