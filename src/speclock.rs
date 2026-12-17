//! Roadmap X5: frozen contracts (ADR 0042).
//!
//! `kei spec-lock` records what a package promises: the signature,
//! `requires` and `ensures` of every public function and property, every
//! `example`, the definitions those contracts use, and the public types. The
//! record is `kei.spec` in the package directory (`NAME.spec` beside a single
//! file). While it exists, every command that loads the package compares
//! against it and stops on any difference (K0604), so an agent can change
//! implementations and proofs but not what they prove. Accepting a change is
//! a human decision: review it, then run `kei spec-lock` again. The MCP server
//! does not offer this command.

use crate::ast::{FnDecl, FnKind, Program};
use crate::astdump;
use crate::diag::{Diag, Span};
use crate::{pretty, Opts};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const VERSION: u64 = 1;

/// Where the record of `path` lives.
pub fn lock_file(path: &str) -> PathBuf {
    let p = Path::new(path.trim_end_matches("/..."));
    if p.extension().is_some_and(|e| e == "kei") {
        p.with_extension("spec")
    } else {
        p.join("kei.spec")
    }
}

/// One frozen item: what it is, its text for people, and a hash of its
/// meaning that ignores layout and source positions.
#[derive(Clone)]
struct Entry {
    group: &'static str,
    name: String,
    kind: String,
    text: Vec<String>,
    hash: String,
    span: Span,
    /// named by its callers (a generic instance): compared, not missed
    unstable: bool,
}

fn short_hash(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The names the front end makes up: lifted lambdas (`lambda_12_7`, named
/// after the position of the literal) and the binders of recursive
/// payloads (`__box3`, numbered across the file). They change when unrelated
/// code moves, so they are numbered again by first appearance before
/// hashing. A name the user declared is never renumbered.
fn made_up(prog: &Program, s: &str) -> Vec<String> {
    let lambdas: std::collections::HashSet<String> =
        prog.fns.iter().filter(|f| f.name == format!("lambda_{}_{}", f.span.line, f.span.col)).map(|f| f.name.clone()).collect();
    let mut out: Vec<String> = vec![];
    let b = s.as_bytes();
    for prefix in ["lambda_", "__box"] {
        let mut from = 0;
        while let Some(i) = s[from..].find(prefix).map(|i| i + from) {
            let mut j = i + prefix.len();
            while j < b.len() && (b[j].is_ascii_digit() || (prefix == "lambda_" && b[j] == b'_')) {
                j += 1;
            }
            let name = s[i..j].trim_end_matches('_').to_string();
            // binders are `x__box3`: the counter follows the user's name
            let is_gen =
                if prefix == "lambda_" { lambdas.contains(&name) } else { name.len() > prefix.len() && declared(prog, &name).is_none() };
            if is_gen && !out.contains(&name) {
                out.push(name);
            }
            from = j.max(i + 1);
        }
    }
    out.sort_by_key(|n| s.find(n.as_str()));
    out
}

/// Replace each made-up name by its number; `lambda_8_2` must not match
/// inside `lambda_8_27`.
fn renumber(s: &str, names: &[String]) -> String {
    let mut out = s.to_string();
    // longest first, so that a name is never replaced inside a longer one
    let mut order: Vec<(usize, &String)> = names.iter().enumerate().collect();
    order.sort_by_key(|(_, n)| std::cmp::Reverse(n.len()));
    for (k, n) in order {
        let tag = if n.starts_with("lambda_") { format!("lambda#{k}") } else { format!("__box#{k}") };
        let mut res = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(i) = rest.find(n.as_str()) {
            let after = rest.as_bytes().get(i + n.len()).copied();
            res.push_str(&rest[..i]);
            if after.is_some_and(|c| c.is_ascii_digit() || c == b'_') {
                res.push_str(n);
            } else {
                res.push_str(&tag);
            }
            rest = &rest[i + n.len()..];
        }
        res.push_str(rest);
        out = res;
    }
    out
}

/// What is hashed: the position-free dump with made-up names renumbered.
fn canon(prog: &Program, raw: &str) -> String {
    renumber(raw, &made_up(prog, raw))
}

/// Every identifier in a dump, to find the declarations it refers to. A
/// local that shares a declaration's name only freezes more, never less.
fn idents(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    for c in s.chars() {
        // names keep their package, type arguments and specialization:
        // `std/strings.at`, `Pair<Int,Str>`, `map@double`
        if c.is_alphanumeric() || c == '_' || c == '.' || c == '/' || c == '<' || c == '>' || c == ',' || c == '@' {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What is frozen of a function: its parameters (names, `inout`, types),
/// result type, `requires` and `ensures`, and its body when the body is
/// what it means (a `spec fn`, a function whose body is one `return`, an
/// `example` or a `property`). Never its `decreases` clause: how a body
/// terminates is not what it promises.
fn fn_dump(f: &FnDecl) -> String {
    let mut t = format!("{} {}(", crate::kind_label(f), f.public);
    for p in &f.params {
        t.push_str(&format!("{} {}{} ; ", p.name, if p.inout { "inout " } else { "" }, astdump::ty(&p.ty)));
    }
    t.push_str(&format!(") -> {}", astdump::ty(&f.ret)));
    for e in &f.requires {
        t.push_str(&format!(" R{}", astdump::expr(e)));
    }
    for e in &f.ensures {
        t.push_str(&format!(" E{}", astdump::expr(e)));
    }
    if meaning_in_body(f) {
        t.push_str(&format!(" B{}", astdump::body(&f.body)));
    }
    crate::strip_positions(&t)
}

fn meaning_in_body(f: &FnDecl) -> bool {
    matches!(f.kind, FnKind::Spec | FnKind::Example | FnKind::Property) || f.expr_body().is_some()
}

fn fn_text(prog: &Program, f: &FnDecl, files: &[String]) -> Vec<String> {
    let joined = canon(prog, &fn_text_raw(f, files).join("\n"));
    joined.split('\n').map(str::to_string).collect()
}

fn fn_text_raw(f: &FnDecl, files: &[String]) -> Vec<String> {
    if matches!(f.kind, FnKind::Example | FnKind::Property) {
        let src = crate::example_source(files.get(f.span.file as usize), f.span.line);
        if !src.is_empty() {
            return src;
        }
    }
    let mut g = f.clone();
    g.decreases = None;
    let mut text = pretty::contract(&g);
    if let Some(b) = f.expr_body() {
        text.push(format!("    = {}", pretty::expr(b)));
    }
    text
}

fn type_dump(prog: &Program, name: &str) -> Option<(String, String, Vec<String>, Span)> {
    if let Some(t) = prog.types.iter().find(|t| t.name == name) {
        let d = format!("type {} {} {}", t.public, astdump::ty(&t.base), astdump::expr(&t.pred));
        let text =
            format!("{}type {} = {} where {}", if t.public { "pub " } else { "" }, t.name, pretty::ty(&t.base), pretty::expr(&t.pred));
        return Some(("type".into(), crate::strip_positions(&d), vec![text], t.span));
    }
    if let Some(st) = prog.structs.iter().find(|t| t.name == name) {
        let d: Vec<String> = st.fields.iter().map(|(n, t)| format!("{n} : {} ;", astdump::ty(t))).collect();
        let shown: Vec<String> = st.fields.iter().map(|(n, t)| format!("{n}: {}", pretty::ty(t))).collect();
        let text = format!("{}struct {} {{ {} }}", if st.public { "pub " } else { "" }, st.name, shown.join(", "));
        return Some(("struct".into(), crate::strip_positions(&format!("struct {} {}", st.public, d.join(" "))), vec![text], st.span));
    }
    if let Some(e) = prog.enums.iter().find(|t| t.name == name) {
        let d: Vec<String> = e
            .variants
            .iter()
            .map(|v| format!("{} ( {} ) ;", v.name, v.fields.iter().map(astdump::ty).collect::<Vec<_>>().join(" ; ")))
            .collect();
        let shown: Vec<String> = e
            .variants
            .iter()
            .map(|v| {
                if v.fields.is_empty() {
                    v.name.clone()
                } else {
                    format!("{}({})", v.name, v.fields.iter().map(pretty::ty).collect::<Vec<_>>().join(", "))
                }
            })
            .collect();
        let text = format!("{}enum {} {{ {} }}", if e.public { "pub " } else { "" }, e.name, shown.join(", "));
        return Some(("enum".into(), crate::strip_positions(&format!("enum {} {}", e.public, d.join(" "))), vec![text], e.span));
    }
    None
}

/// A name that the callers decide: a generic instance (`f<Int>`), a copy
/// of a function for a function value (`apply@double`) or a lifted lambda
/// (`lambda_12_7`). Such an entry is compared when it is there but not
/// missed when it is gone. Decided from the name and the program, never
/// from the record, so a record cannot exempt an entry.
fn unstable(prog: &Program, protocols: &[String], name: &str) -> bool {
    // `lambda_7_27`, `pre_of_lambda_7_27`, `any<Int>@lambda_7_27`: a lifted
    // lambda (its declaration sits at that position) or one that is gone
    let made_up_lambda = name.match_indices("lambda_").any(|(i, _)| {
        let tail = &name[i + 7..];
        let a = tail.bytes().take_while(u8::is_ascii_digit).count();
        let rest = &tail[a..];
        let b = rest.strip_prefix('_').map(|r| r.bytes().take_while(u8::is_ascii_digit).count()).unwrap_or(0);
        if a == 0 || b == 0 {
            return false;
        }
        let lam = &name[i..i + 7 + a + 1 + b];
        prog.find_fn(lam).is_none_or(|f| f.name == format!("lambda_{}_{}", f.span.line, f.span.col))
    });
    let copy = name.split_once('@').is_some_and(|(owner, _)| !protocols.iter().any(|p| p == owner));
    name.contains('<') || copy || made_up_lambda
}

/// Owners of the `P@x` names that protocols and actors generate: these are
/// stable, unlike the copies made for function values.
fn protocol_owners(prog: &Program, record: Option<&Record>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let owner = |n: &str| n.split_once('@').map(|(o, _)| o.to_string());
    for p in &prog.protocols {
        out.extend(owner(&p.init));
        out.extend(p.actions.iter().filter_map(|a| owner(&a.func)));
    }
    for a in &prog.actors {
        out.extend(owner(&a.view));
    }
    // a protocol that was removed altogether: its state struct is in the record
    if let Some(r) = record {
        out.extend(r.iter().filter(|(_, l)| l.group == "types").map(|(n, _)| n.clone()));
    }
    out.sort();
    out.dedup();
    out
}

/// The roots of what a package promises, and everything their meaning
/// depends on: the declarations their signatures, contracts and (where the
/// body is the meaning) bodies name, transitively, whatever their
/// visibility and wherever they are declared.
fn entries(prog: &Program, files: &[String]) -> Vec<Entry> {
    let mut todo: Vec<String> = vec![];
    for f in &prog.fns {
        let root = match f.kind {
            FnKind::Function | FnKind::Spec => f.public,
            FnKind::Example | FnKind::Property => true,
            _ => false,
        };
        // specializations for function values are copies of a template
        // whose callers decide their names; the template is not in the
        // program, so they are left out (ADR 0042)
        let lifted = f.name == format!("lambda_{}_{}", f.span.line, f.span.col);
        // only this package's own declarations are roots; what they use from
        // other packages is reached through them
        if root && !f.name.contains('@') && !f.name.contains('.') && !lifted {
            todo.push(f.name.clone());
        }
    }
    for t in prog
        .types
        .iter()
        .map(|t| (&t.name, t.public))
        .chain(prog.structs.iter().map(|t| (&t.name, t.public)))
        .chain(prog.enums.iter().map(|t| (&t.name, t.public)))
    {
        if t.1 && !t.0.contains('.') {
            todo.push(t.0.clone());
        }
    }
    // a protocol is a specification: its state, initial state, actions
    // (bodies included) and invariants; an actor promises its view
    for p in &prog.protocols {
        todo.push(p.state.clone());
        todo.push(p.init.clone());
        todo.extend(p.actions.iter().map(|a| a.func.clone()));
        todo.extend(p.invariants.iter().map(|i| i.func.clone()));
    }
    todo.extend(prog.actors.iter().map(|a| a.view.clone()));
    // a constructor or a pattern names the variant, not its enum
    let mut variants: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for e in &prog.enums {
        let pkg = e.name.rsplit_once('.').map(|(p, _)| format!("{p}.")).unwrap_or_default();
        for v in &e.variants {
            variants.entry(format!("{pkg}{}", v.name)).or_default().push(e.name.clone());
        }
    }
    let protocols = protocol_owners(prog, None);
    let mut out: Vec<Entry> = vec![];
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    while let Some(n) = todo.pop() {
        if !seen.insert(n.clone()) {
            continue;
        }
        let refs;
        if let Some(f) = prog.find_fn(&n) {
            if f.kind == FnKind::Lemma || f.kind == FnKind::Extern && !f.public {
                continue;
            }
            let d = fn_dump(f);
            refs = idents(&d);
            let h = short_hash(&canon(prog, &d));
            out.push(Entry {
                group: if !n.contains('.')
                    && (f.public && matches!(f.kind, FnKind::Function | FnKind::Property) || f.kind == FnKind::Example)
                {
                    "functions"
                } else {
                    "definitions"
                },
                name: n.clone(),
                kind: crate::kind_label(f).to_string(),
                text: fn_text(prog, f, files),
                hash: h,
                span: f.span,
                unstable: unstable(prog, &protocols, &n),
            });
        } else if let Some((kind, d, text, span)) = type_dump(prog, &n) {
            refs = idents(&d);
            out.push(Entry {
                group: "types",
                name: n.clone(),
                kind,
                text,
                hash: short_hash(&canon(prog, &d)),
                span,
                unstable: n.contains('<'),
            });
        } else {
            continue;
        }
        for r in refs {
            if let Some(es) = variants.get(&r) {
                todo.extend(es.iter().filter(|e| !seen.contains(*e)).cloned());
            }
            if !seen.contains(&r) && r != n {
                todo.push(r);
            }
        }
    }
    out.sort_by(|a, b| (a.group, &a.name).cmp(&(b.group, &b.name)));
    out
}

fn to_json(es: &[Entry]) -> Value {
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for g in ["functions", "definitions", "types"] {
        groups.insert(g, vec![]);
    }
    for e in es {
        groups.get_mut(e.group).unwrap().push(json!({"name": e.name, "kind": e.kind, "hash": e.hash, "text": e.text}));
    }
    json!({
        "kei_spec_version": VERSION,
        "note": "Frozen contracts (kei spec-lock). Change them only after a human has reviewed the change, by running `kei spec-lock` again.",
        "functions": groups["functions"],
        "definitions": groups["definitions"],
        "types": groups["types"],
    })
}

/// The text of the record of a program, as `kei spec-lock` writes it.
pub fn record(prog: &Program, files: &[String]) -> String {
    serde_json::to_string_pretty(&to_json(&entries(prog, files))).unwrap() + "\n"
}

/// A frozen item as recorded.
struct Locked {
    group: String,
    hash: String,
    text: Vec<String>,
}

/// A record: each frozen item by name.
type Record = BTreeMap<String, Locked>;

/// Read a record. Only a missing file means "not frozen": a record that
/// cannot be read or understood is an error, never an unlocked package.
fn read(file: &Path) -> Result<Option<Record>, String> {
    let text = match std::fs::read(file) {
        Ok(b) => String::from_utf8(b).map_err(|_| format!("{} is not UTF-8 text", file.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", file.display())),
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} is not a valid record: {e}", file.display()))?;
    if v["kei_spec_version"].as_u64() != Some(VERSION) {
        return Err(format!("{} has an unknown kei_spec_version (expected {VERSION})", file.display()));
    }
    let mut out = BTreeMap::new();
    for g in ["functions", "definitions", "types"] {
        let Some(items) = v[g].as_array() else { return Err(format!("{} has no `{g}` list", file.display())) };
        for it in items {
            let (Some(n), Some(h)) = (it["name"].as_str(), it["hash"].as_str()) else {
                return Err(format!("{}: an entry in `{g}` has no name or hash", file.display()));
            };
            let text = it["text"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect();
            out.insert(n.to_string(), Locked { group: g.to_string(), hash: h.to_string(), text });
        }
    }
    Ok(Some(out))
}

/// The record that applies to `path`: its own, or an error when `path` is
/// one file of a frozen package (loading it alone would skip the package's
/// record).
fn applicable(path: &str) -> Result<Option<(PathBuf, Record)>, String> {
    let file = lock_file(path);
    if let Some(l) = read(&file)? {
        return Ok(Some((file, l)));
    }
    let p = Path::new(path.trim_end_matches("/..."));
    if p.is_dir() {
        // a file frozen on its own, loaded as part of its directory
        let frozen: Vec<String> = std::fs::read_dir(p)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|f| f.extension().is_some_and(|x| x == "spec") && f.with_extension("kei").exists())
                    .map(|f| f.with_extension("kei").display().to_string())
                    .collect()
            })
            .unwrap_or_default();
        if !frozen.is_empty() {
            return Err(format!(
                "{} is frozen on its own (beside it is a .spec record); check it as a file, or freeze the whole directory with `kei spec-lock {}`",
                frozen.join(", "),
                p.display()
            ));
        }
    }
    if p.extension().is_some_and(|e| e == "kei") {
        let pkg = p.parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
        let outer = pkg.join("kei.spec");
        if outer.exists() {
            return Err(format!(
                "{path} is part of a package whose contracts are frozen in {}; check the package directory {} instead",
                outer.display(),
                pkg.display()
            ));
        }
    }
    Ok(None)
}

/// Text compared without comments and without white space outside string
/// literals: an example's or property's source may be re-laid out freely
/// (the hash still compares its meaning exactly).
fn same_text(a: &[String], b: &[String]) -> bool {
    fn norm(ls: &[String]) -> String {
        let mut out = String::new();
        for l in ls {
            let mut in_str = false;
            let mut esc = false;
            let cs: Vec<char> = l.chars().collect();
            let mut k = 0;
            while k < cs.len() {
                let c = cs[k];
                if in_str {
                    out.push(c);
                    if esc {
                        esc = false;
                    } else if c == '\\' {
                        esc = true;
                    } else if c == '"' {
                        in_str = false;
                    }
                } else if c == '/' && cs.get(k + 1) == Some(&'/') {
                    break;
                } else if !c.is_whitespace() {
                    if c == '"' {
                        in_str = true;
                    }
                    out.push(c);
                }
                k += 1;
            }
        }
        out
    }
    norm(a) == norm(b)
}

fn noun(group: &str) -> &'static str {
    match group {
        "functions" => "contract",
        "definitions" => "definition",
        _ => "type",
    }
}

fn indent(lines: &[String], mark: &str) -> String {
    lines.iter().map(|l| format!("\n  {mark} {l}")).collect()
}

/// Where `name` is still declared in the package, if it is.
fn declared(prog: &Program, name: &str) -> Option<Span> {
    prog.find_fn(name)
        .map(|f| f.span)
        .or_else(|| prog.types.iter().find(|t| t.name == name).map(|t| t.span))
        .or_else(|| prog.structs.iter().find(|t| t.name == name).map(|t| t.span))
        .or_else(|| prog.enums.iter().find(|t| t.name == name).map(|t| t.span))
}

/// For the certificate: the record that the package matched, with a hash
/// of its content, so that `kei cert --diff` sees a changed or removed one.
pub fn summary(path: &str) -> Value {
    let file = lock_file(path);
    match std::fs::read(&file) {
        Ok(b) => json!({"file": file.display().to_string(), "hash": short_hash(&String::from_utf8_lossy(&b))}),
        Err(_) => Value::Null,
    }
}

/// Compare a loaded package with its record. No record: nothing to check.
pub fn check(path: &str, prog: &Program, files: &[String]) -> Vec<Diag> {
    let (file, locked) = match applicable(path) {
        Ok(Some(l)) => l,
        Ok(None) => return vec![],
        Err(e) => return vec![Diag::error("K0604", Span::default(), e)],
    };
    let hint = format!(
        "the contracts in {} are frozen: change the implementation or the proof, not the contract; if the contract itself must change, stop and ask a human to review it and run `kei spec-lock`",
        file.display()
    );
    let mut out = vec![];
    let now = entries(prog, files);
    for e in &now {
        match locked.get(&e.name) {
            // the text is compared too: a record whose hash was rewritten
            // under the old text does not match
            Some(l) if l.hash == e.hash && same_text(&l.text, &e.text) && l.group == e.group => {}
            Some(l) => out.push(
                Diag::error(
                    "K0604",
                    e.span,
                    format!(
                        "the {} of `{}` differs from {}:{}{}",
                        noun(e.group),
                        e.name,
                        file.display(),
                        indent(&l.text, "-"),
                        indent(&e.text, "+")
                    ),
                )
                .with_hint(&hint),
            ),
            None if e.unstable => {}
            None => out.push(
                Diag::error(
                    "K0604",
                    e.span,
                    format!("`{}` is not in {}: a new {} needs review:{}", e.name, file.display(), noun(e.group), indent(&e.text, "+")),
                )
                .with_hint(&hint),
            ),
        }
    }
    let owners = protocol_owners(prog, Some(&locked));
    for (n, l) in &locked {
        if unstable(prog, &owners, n) || now.iter().any(|e| &e.name == n) {
            continue;
        }
        let span = declared(prog, n);
        let why = if span.is_some() {
            "is no longer part of what the package promises (made private, or no frozen contract uses it any more)"
        } else {
            "is no longer in the package"
        };
        out.push(
            Diag::error(
                "K0604",
                span.unwrap_or_default(),
                format!("`{n}` is frozen in {} but {why}:{}", file.display(), indent(&l.text, "-")),
            )
            .with_hint(&hint),
        );
    }
    out
}

/// `kei spec-lock [path] [--json]`: write the record, and say what changed
/// since the previous one.
pub fn cmd(path: &str, o: &Opts) -> i32 {
    let (prog, files) = match crate::front::load_checked(path) {
        Ok(x) => x,
        Err((mut d, files)) => {
            crate::emit(&mut d, &files, o.json, json!({"ok": false}));
            return 1;
        }
    };
    let file = lock_file(path);
    if !file.exists() {
        if let Err(e) = applicable(path) {
            eprintln!("error[K0604]: {e}");
            return 1;
        }
    }
    let before = check(path, &prog, &files);
    let had = file.exists();
    let es = entries(&prog, &files);
    let text = record(&prog, &files);
    if let Err(e) = std::fs::write(&file, text) {
        eprintln!("error: cannot write {}: {e}", file.display());
        return 1;
    }
    let count = |g: &str| es.iter().filter(|e| e.group == g).count();
    let changes: Vec<String> = if had { before.iter().map(|d| d.message.clone()).collect() } else { vec![] };
    if o.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true, "file": file.display().to_string(), "functions": count("functions"),
                "definitions": count("definitions"), "types": count("types"), "accepted_changes": changes,
            }))
            .unwrap()
        );
    } else {
        for c in &changes {
            eprintln!("accepted: {c}");
        }
        eprintln!(
            "wrote {}: {} contract(s), {} definition(s), {} type(s) frozen",
            file.display(),
            count("functions"),
            count("definitions"),
            count("types")
        );
    }
    0
}
