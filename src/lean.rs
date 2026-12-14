//! Lean 4 export of proof obligations (roadmap V6, ADR 0044).
//!
//! An obligation that the SMT solver cannot decide (`K0302`), such as a fact
//! of nonlinear arithmetic, can be proved in Lean 4 instead:
//!
//! 1. `kei export-lean PATH` writes a Lake project in `lean/` beside the
//!    package: `KeiObligations.lean` states each undecided obligation as a
//!    `def NAME : Prop`, and `Proofs.lean` (created once, then the user's)
//!    holds `theorem NAME : KeiObligations.NAME := by ...`.
//! 2. `kei verify` (and `cert`, `build`, ...) look up an undecided
//!    obligation's theorem by name, and accept it only when Lean checks it
//!    against the statement Kei makes again from the obligation itself (not
//!    against the project's copy, which anyone could edit), and the proof
//!    depends on no axiom beyond Lean's standard three (no `sorry`).
//!
//! The translation is exact for what it accepts: integers and booleans,
//! `+ - *`, division and remainder by a nonzero literal (truncating as in
//! Kei, or Euclidean), comparisons, the connectives and `if`. A hypothesis
//! it cannot translate is left out, which only makes the statement
//! stronger; a goal it cannot translate means no export.

use crate::verify::Sx;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The Lean toolchain that `kei export-lean` writes into `lean-toolchain`.
pub const TOOLCHAIN: &str = "leanprover/lean4:v4.36.0";

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Int,
    Bool,
}

struct Tr<'a> {
    /// declared constants: SMT name -> sort
    consts: &'a HashMap<String, Sort>,
    /// constants used, SMT name -> Lean name
    used: BTreeMap<String, String>,
}

impl Tr<'_> {
    fn lean_name(&mut self, smt: &str) -> String {
        if let Some(n) = self.used.get(smt) {
            return n.clone();
        }
        let base: String = smt.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let base = if base.starts_with(|c: char| c.is_ascii_digit() || c == '_') { format!("v{base}") } else { base };
        let mut n = base.clone();
        while self.used.values().any(|v| *v == n) {
            n.push('\'');
        }
        self.used.insert(smt.to_string(), n.clone());
        n
    }

    /// The term in Lean, and its sort.
    fn term(&mut self, x: &Sx) -> Option<(String, Sort)> {
        use Sort::*;
        match x {
            Sx::A(a) => {
                if a.bytes().all(|b| b.is_ascii_digit()) {
                    // typed, or Lean reads a literal-only term as a Nat
                    return Some((format!("({a} : Int)"), Int));
                }
                match a.as_str() {
                    "true" => Some(("True".into(), Bool)),
                    "false" => Some(("False".into(), Bool)),
                    _ => {
                        let s = *self.consts.get(a)?;
                        Some((self.lean_name(a), s))
                    }
                }
            }
            Sx::L(items) => {
                let (Sx::A(op), args) = items.split_first()? else { return None };
                let ints =
                    |t: &mut Self| -> Option<Vec<String>> { args.iter().map(|a| t.term(a).filter(|r| r.1 == Int).map(|r| r.0)).collect() };
                let bools =
                    |t: &mut Self| -> Option<Vec<String>> { args.iter().map(|a| t.term(a).filter(|r| r.1 == Bool).map(|r| r.0)).collect() };
                let two = |v: Vec<String>| -> Option<(String, String)> {
                    let [a, b]: [String; 2] = v.try_into().ok()?;
                    Some((a, b))
                };
                Some(match op.as_str() {
                    "+" | "*" if args.len() >= 2 => (format!("({})", ints(self)?.join(&format!(" {op} "))), Int),
                    "-" if args.len() == 1 => (format!("(-{})", ints(self)?[0]), Int),
                    "-" if args.len() >= 2 => (format!("({})", ints(self)?.join(" - ")), Int),
                    "tdiv" | "tmod" | "div" | "mod" => {
                        // a zero divisor means different things to SMT and Lean
                        if !nonzero_literal(args.get(1)?) {
                            return None;
                        }
                        let (a, b) = two(ints(self)?)?;
                        let f = match op.as_str() {
                            "tdiv" => "Int.tdiv",
                            "tmod" => "Int.tmod",
                            "div" => "Int.ediv",
                            _ => "Int.emod",
                        };
                        (format!("({f} {a} {b})"), Int)
                    }
                    "<=" | "<" | ">=" | ">" => {
                        let (a, b) = two(ints(self)?)?;
                        let o = match op.as_str() {
                            "<=" => "≤",
                            ">=" => "≥",
                            o => o,
                        };
                        (format!("({a} {o} {b})"), Bool)
                    }
                    "=" | "distinct" if args.len() == 2 => {
                        let (a, sa) = self.term(&args[0])?;
                        let (b, sb) = self.term(&args[1])?;
                        if sa != sb {
                            return None;
                        }
                        let o = match (op.as_str(), sa) {
                            ("=", Int) => "=",
                            ("=", Bool) => "↔",
                            (_, Int) => "≠",
                            (_, Bool) => return Some((format!("(¬({a} ↔ {b}))"), Bool)),
                        };
                        (format!("({a} {o} {b})"), Bool)
                    }
                    "and" | "or" if !args.is_empty() => {
                        let o = if op == "and" { " ∧ " } else { " ∨ " };
                        (format!("({})", bools(self)?.join(o)), Bool)
                    }
                    "not" if args.len() == 1 => (format!("(¬{})", bools(self)?[0]), Bool),
                    "=>" if args.len() == 2 => {
                        let (a, b) = two(bools(self)?)?;
                        (format!("({a} → {b})"), Bool)
                    }
                    "ite" if args.len() == 3 => {
                        let (c, sc) = self.term(&args[0])?;
                        let (a, sa) = self.term(&args[1])?;
                        let (b, sb) = self.term(&args[2])?;
                        if sc != Bool || sa != sb {
                            return None;
                        }
                        (format!("(if {c} then {a} else {b})"), sa)
                    }
                    _ => return None,
                })
            }
        }
    }
}

fn nonzero_literal(x: &Sx) -> bool {
    match x {
        Sx::A(a) => a.bytes().all(|b| b.is_ascii_digit()) && a.bytes().any(|b| b != b'0'),
        Sx::L(v) => matches!(v.as_slice(), [Sx::A(m), y] if m == "-" && nonzero_literal(y)),
    }
}

/// An obligation as a Lean proposition, or None if its goal is outside the
/// fragment. `consts` are the declared constants with their SMT sorts.
pub fn statement(consts: &[(String, String)], facts: &[&str], goal: &str) -> Option<String> {
    let sorts: HashMap<String, Sort> = consts
        .iter()
        .filter_map(|(n, s)| match s.as_str() {
            "Int" => Some((n.clone(), Sort::Int)),
            "Bool" => Some((n.clone(), Sort::Bool)),
            _ => None,
        })
        .collect();
    let mut tr = Tr { consts: &sorts, used: BTreeMap::new() };
    let (g, gs) = tr.term(&crate::verify::parse_term(goal)?)?;
    if gs != Sort::Bool {
        return None;
    }
    let mut hyps: Vec<String> = Vec::new();
    for f in facts {
        // a hypothesis outside the fragment is dropped: fewer hypotheses
        // only make the statement harder to prove, never easier
        let saved = tr.used.clone();
        match crate::verify::parse_term(f).and_then(|x| tr.term(&x)) {
            Some((h, Sort::Bool)) if h != "True" => {
                if !hyps.contains(&h) {
                    hyps.push(h)
                }
            }
            _ => tr.used = saved,
        }
    }
    let binders: Vec<String> =
        tr.used.iter().map(|(smt, n)| format!("({n} : {})", if sorts[smt] == Sort::Int { "Int" } else { "Prop" })).collect();
    let mut s = String::new();
    if !binders.is_empty() {
        s.push_str(&format!("∀ {},\n    ", binders.join(" ")));
    }
    for h in &hyps {
        s.push_str(&format!("{h} →\n    "));
    }
    s.push_str(&g);
    Some(s)
}

/// The theorem name of an obligation: the function, the kind of
/// obligation and a hash of the statement, so that a changed obligation
/// needs a new proof.
pub fn theorem_name(func: &str, kind: &str, statement: &str) -> String {
    let h = Sha256::digest(statement.as_bytes());
    let hex: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let clean = |s: &str| -> String {
        let mut out = String::new();
        for c in s.chars() {
            if c.is_ascii_alphanumeric() {
                out.push(c);
            } else if !out.ends_with('_') {
                out.push('_');
            }
        }
        out.trim_matches('_').to_string()
    };
    format!("{}_{}_{hex}", clean(func), clean(kind))
}

/// One undecided obligation that Lean may prove.
#[derive(Clone, Debug)]
pub struct Obligation {
    pub name: String,
    pub statement: String,
    /// "in `f`: could not decide ..." and where, for the comments
    pub what: String,
}

/// The Lake project for `path`: `lean/` in a package directory, and
/// `lean-NAME/` beside a single file NAME.kei (files in one directory are
/// separate programs).
pub fn project_dir(path: &str) -> PathBuf {
    let p = Path::new(path.trim_end_matches("/..."));
    if p.is_dir() {
        return p.join("lean");
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    p.parent().map(Path::to_path_buf).unwrap_or_default().join(format!("lean-{stem}"))
}

fn header() -> &'static str {
    "-- Generated by `kei export-lean`; do not edit. Prove each statement in Proofs.lean.\nopen Classical\n\n"
}

/// The statements file.
pub fn obligations_file(obs: &[Obligation]) -> String {
    let mut s = String::from(header());
    s.push_str("namespace KeiObligations\n\n");
    for o in obs {
        s.push_str(&format!("/-- {} -/\ndef {} : Prop :=\n  {}\n\n", o.what, o.name, o.statement));
    }
    s.push_str("end KeiObligations\n");
    s
}

/// A proof stub for each obligation.
pub fn stubs(obs: &[Obligation]) -> String {
    obs.iter().map(|o| format!("theorem {} : KeiObligations.{} := by\n  sorry\n\n", o.name, o.name)).collect()
}

/// What `export` found in an existing Proofs.lean.
pub struct Exported {
    /// obligations with no theorem yet
    pub missing: Vec<Obligation>,
    /// theorems for statements Kei no longer asks for (the code or the
    /// contract changed, so the statement and its hash did): they no longer
    /// build and should be deleted
    pub stale: Vec<String>,
}

/// Write the project: toolchain, Lake file and statements always; the
/// proofs file only if it does not exist yet.
pub fn export(dir: &Path, obs: &[Obligation]) -> std::io::Result<Exported> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("lean-toolchain"), format!("{TOOLCHAIN}\n"))?;
    std::fs::write(dir.join("lakefile.toml"), LAKEFILE)?;
    std::fs::write(dir.join(".gitignore"), ".lake/\nlake-manifest.json\n")?;
    std::fs::write(dir.join("KeiObligations.lean"), obligations_file(obs))?;
    let proofs = dir.join("Proofs.lean");
    if !proofs.exists() {
        std::fs::write(&proofs, format!("import KeiObligations\nopen Classical\n\n{}", stubs(obs)))?;
        return Ok(Exported { missing: Vec::new(), stale: Vec::new() });
    }
    let text = std::fs::read_to_string(&proofs)?;
    let mut stale: Vec<String> = text
        .split("KeiObligations.")
        .skip(1)
        .filter_map(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_')).next())
        .filter(|n| !n.is_empty() && !obs.iter().any(|o| o.name == *n))
        .map(str::to_string)
        .collect();
    stale.sort();
    stale.dedup();
    Ok(Exported { missing: obs.iter().filter(|o| !declares(&text, &o.name)).cloned().collect(), stale })
}

/// Whether the proofs text declares a theorem of that name.
pub fn declares(text: &str, name: &str) -> bool {
    text.lines().any(|l| {
        let mut w = l.split_whitespace();
        matches!(w.next(), Some("theorem" | "lemma")) && w.next() == Some(name)
    })
}

/// A tool of the Lean toolchain: `$KEI_LEAN/bin/NAME` or NAME on the PATH.
fn tool(name: &str) -> PathBuf {
    match std::env::var_os("KEI_LEAN") {
        Some(d) => PathBuf::from(d).join("bin").join(name),
        None => PathBuf::from(name),
    }
}

/// Only the statements and the proofs: no other library, no build script.
const LAKEFILE: &str =
    "name = \"kei_proofs\"\ndefaultTargets = [\"Proofs\"]\n\n[[lean_lib]]\nname = \"KeiObligations\"\n\n[[lean_lib]]\nname = \"Proofs\"\n";

/// Words a proof never needs that could let it change what a statement
/// means or skip the kernel: new syntax, metaprograms, axioms, attributes,
/// options and foreign code. Matched outside comments.
const FORBIDDEN: [&str; 25] = [
    "axiom",
    "macro",
    "macro_rules",
    "syntax",
    "notation",
    "infix",
    "infixl",
    "infixr",
    "prefix",
    "postfix",
    "elab",
    "elab_rules",
    "run_cmd",
    "run_elab",
    "run_meta",
    "#eval",
    "unsafe",
    "implemented_by",
    "extern",
    "opaque",
    "set_option",
    "attribute",
    "initialize",
    "module",
    "declare_syntax_cat",
];

/// The text without comments, or None when it has what this reading of
/// Lean's lexer could get wrong (strings, «quoted names», an unclosed
/// comment).
fn strip_comments(text: &str) -> Option<String> {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let (mut i, mut depth) = (0, 0usize);
    while i < b.len() {
        let two = (b[i], b.get(i + 1).copied().unwrap_or(' '));
        if depth > 0 {
            match two {
                ('/', '-') => (depth, i) = (depth + 1, i + 2),
                ('-', '/') => (depth, i) = (depth - 1, i + 2),
                _ => i += 1,
            }
            if depth == 0 {
                out.push(' ');
            }
            continue;
        }
        match two {
            ('/', '-') => (depth, i) = (1, i + 2),
            ('-', '-') => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            }
            ('"' | '«' | '»', _) => return None,
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    (depth == 0).then_some(out)
}

/// Why a proofs file is refused before Lean runs, if it is: it may import
/// KeiObligations only (Lean's prelude has the tactics a proof needs and no
/// way to extend the elaborator), and none of the forbidden words.
pub fn forbidden(text: &str) -> Option<String> {
    let Some(code) = strip_comments(text) else {
        return Some("a string literal, a «quoted name» or an unclosed comment".into());
    };
    if code.contains("@[") {
        return Some("an attribute `@[..]`".into());
    }
    let words: Vec<&str> =
        code.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '#' || c == '.' || c == '\'')).filter(|w| !w.is_empty()).collect();
    for (k, w) in words.iter().enumerate() {
        if *w == "import" && words.get(k + 1) != Some(&"KeiObligations") {
            return Some(format!("`import {}` (only `import KeiObligations`)", words.get(k + 1).unwrap_or(&"")));
        }
        for part in w.split('.') {
            if FORBIDDEN.contains(&part) {
                return Some(format!("`{part}`"));
            }
        }
    }
    None
}

/// Lean's own axioms; anything else (`sorryAx`, `Lean.ofReduceBool`) is refused.
const STANDARD_AXIOMS: [&str; 3] = ["propext", "Classical.choice", "Quot.sound"];

/// How long one Lean step may take.
const LEAN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

/// Run a toolchain command in `dir` with a time limit. Returns whether it
/// succeeded and its output (stdout then stderr).
fn run(dir: &Path, program: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let out = dir.join(".kei-out");
    let err = dir.join(".kei-err");
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdout(std::fs::File::create(&out).map_err(|e| e.to_string())?)
        .stderr(std::fs::File::create(&err).map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| format!("cannot run {} ({e}); set KEI_LEAN to a Lean 4 toolchain directory", program.display()))?;
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > LEAN_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("`{} {}` took longer than {} seconds", program.display(), args.join(" "), LEAN_TIMEOUT.as_secs()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let text = std::fs::read_to_string(&out).unwrap_or_default() + &std::fs::read_to_string(&err).unwrap_or_default();
    Ok((status.success(), text))
}

/// A fresh directory only this process uses.
fn private_dir() -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let d = std::env::temp_dir().join(format!("kei-lean-{}-{nanos}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// The outcome of checking a proofs file.
#[derive(Default)]
pub struct Checked {
    /// theorems Lean accepted for the current statements
    pub accepted: Vec<String>,
    /// theorems Proofs.lean declares that were not accepted, and why
    pub rejected: Vec<(String, String)>,
}

/// Check the theorems of `dir/Proofs.lean` that prove obligations in `obs`.
///
/// Lean runs in a fresh private directory that holds only what Kei writes
/// (the Lake file, the toolchain and the statements as Kei makes them now)
/// and the bytes of Proofs.lean that were read and scanned, so nothing in
/// the project (an edited statements file, a build script, old build
/// output) takes part. After `lake build`, `leanchecker` replays every
/// declaration of Proofs through the kernel, and for each theorem a check
/// file states `theorem kei_check : KeiObligations.NAME := @NAME`, which
/// must elaborate with no error or warning and depend on Lean's standard
/// axioms only.
pub fn check(dir: &Path, obs: &[Obligation]) -> Result<Checked, String> {
    let proofs = std::fs::read_to_string(dir.join("Proofs.lean")).unwrap_or_default();
    let wanted: Vec<&Obligation> = obs.iter().filter(|o| declares(&proofs, &o.name)).collect();
    if wanted.is_empty() {
        return Ok(Checked::default());
    }
    if let Some(w) = forbidden(&proofs) {
        return Err(format!("Proofs.lean uses {w}, which a proof does not need and which could change what a statement means"));
    }
    let tmp = private_dir()?;
    let r = check_in(&tmp, &proofs, obs, &wanted);
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn check_in(tmp: &Path, proofs: &str, obs: &[Obligation], wanted: &[&Obligation]) -> Result<Checked, String> {
    let w = |f: &str, s: &str| std::fs::write(tmp.join(f), s).map_err(|e| e.to_string());
    w("lakefile.toml", LAKEFILE)?;
    w("lean-toolchain", &format!("{TOOLCHAIN}\n"))?;
    w("KeiObligations.lean", &obligations_file(obs))?;
    w("Proofs.lean", proofs)?;
    // the error lines, or the first lines when there are none
    let first = |t: &str| {
        let errs: Vec<&str> = t.lines().filter(|l| l.contains("error")).take(4).collect();
        let lines = if errs.is_empty() { t.lines().filter(|l| !l.trim().is_empty()).take(6).collect() } else { errs };
        lines.join(" | ")
    };
    let (ok, out) = run(tmp, &tool("lake"), &["build"])?;
    if !ok {
        return Err(format!(
            "`lake build` failed (a theorem for a statement Kei no longer asks for does not build: run `kei export-lean` to list them): {}",
            first(&out)
        ));
    }
    let checker = tool("leanchecker");
    let (ok, out) = run(tmp, &tool("lake"), &["env", &checker.to_string_lossy(), "Proofs"])?;
    if !ok {
        return Err(format!("the kernel rejected a declaration of Proofs.lean (leanchecker): {}", first(&out)));
    }
    let mut c = Checked::default();
    for o in wanted {
        w(
            "KeiCheckOne.lean",
            &format!(
                "import Proofs\nimport KeiObligations\n\ntheorem kei_check : KeiObligations.{0} := @{0}\n\n#print axioms kei_check\n",
                o.name
            ),
        )?;
        let (ok, out) = run(tmp, &tool("lake"), &["env", &tool("lean").to_string_lossy(), "KeiCheckOne.lean"])?;
        let problem = out.lines().find(|l| l.contains(": error") || l.contains(": warning")).map(str::to_string);
        match (ok, problem) {
            (true, None) if axioms_ok(&out, "kei_check") => c.accepted.push(o.name.clone()),
            (true, None) => {
                let ax = out.lines().find(|l| l.starts_with("'kei_check'")).unwrap_or("no axiom report").to_string();
                c.rejected.push((o.name.clone(), format!("it depends on an axiom beyond propext, Classical.choice and Quot.sound ({ax})")));
            }
            (_, p) => c.rejected.push((
                o.name.clone(),
                format!("it does not prove the statement as Kei makes it now: {}", p.unwrap_or_else(|| first(&out))),
            )),
        }
    }
    Ok(c)
}

/// `#print axioms` output: "'X' depends on axioms: [a, b]" or "'X' does not
/// depend on any axioms".
fn axioms_ok(text: &str, name: &str) -> bool {
    let Some(line) = text.lines().find(|l| l.starts_with(&format!("'{name}'"))) else { return false };
    if line.contains("does not depend on any axioms") {
        return true;
    }
    let Some(list) = line.split_once('[').and_then(|(_, r)| r.split_once(']')).map(|x| x.0) else { return false };
    list.split(',').map(str::trim).all(|a| STANDARD_AXIOMS.contains(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_nonlinear_arithmetic() {
        let consts = vec![("n@1".to_string(), "Int".to_string()), ("a@2".to_string(), "(Array Int Int)".to_string())];
        let s =
            statement(&consts, &["(<= 0 n@1)", "(<= n@1 1000000)", "(= (select a@2 0) 1)"], "(= (tmod (- (* (* n@1 n@1) n@1) n@1) 6) 0)")
                .unwrap();
        assert_eq!(
            s,
            "∀ (n_1 : Int),\n    ((0 : Int) ≤ n_1) →\n    (n_1 ≤ (1000000 : Int)) →\n    ((Int.tmod (((n_1 * n_1) * n_1) - n_1) (6 : Int)) = (0 : Int))"
        );
        // without a variable Lean would read `0 - 1` as a natural number (0)
        assert_eq!(statement(&consts, &[], "(>= (- 0 1) 0)").unwrap(), "(((0 : Int) - (1 : Int)) ≥ (0 : Int))");
    }

    #[test]
    fn refuses_what_it_cannot_translate_exactly() {
        let consts = vec![("x@1".to_string(), "Int".to_string()), ("y@1".to_string(), "Int".to_string())];
        // a division by a variable may divide by zero, which SMT and Lean read differently
        assert!(statement(&consts, &[], "(= (tdiv x@1 y@1) 0)").is_none());
        assert!(statement(&consts, &[], "(= (f x@1) 0)").is_none());
        assert!(statement(&consts, &[], "(= (tdiv x@1 (- 3)) 0)").is_some());
    }

    #[test]
    fn refuses_syntax_and_metaprograms() {
        assert_eq!(forbidden("import KeiObligations\n-- import Lean\n/- macro /- nested -/ -/\ntheorem t' : 1 = 1 := by rfl\n"), None);
        assert_eq!(forbidden("import Std.Tactic\n").as_deref(), Some("`import Std.Tactic` (only `import KeiObligations`)"));
        assert_eq!(forbidden("/- proofs -/ import Lean\n").as_deref(), Some("`import Lean` (only `import KeiObligations`)"));
        assert_eq!(
            forbidden("notation a \" ≤ \" b => True\n").as_deref(),
            Some("a string literal, a «quoted name» or an unclosed comment")
        );
        assert_eq!(
            forbidden("local infixl:65 \" +' \" => f\n").as_deref(),
            Some("a string literal, a «quoted name» or an unclosed comment")
        );
        assert_eq!(
            forbidden("theorem «x/-» : True := trivial\n").as_deref(),
            Some("a string literal, a «quoted name» or an unclosed comment")
        );
        assert_eq!(forbidden("set_option maxHeartbeats 0 in\n").as_deref(), Some("`set_option`"));
        assert_eq!(forbidden("@[simp] theorem t : True := trivial\n").as_deref(), Some("an attribute `@[..]`"));
        assert_eq!(forbidden("#eval 1\n").as_deref(), Some("`#eval`"));
        assert_eq!(forbidden("/- unclosed\n").as_deref(), Some("a string literal, a «quoted name» or an unclosed comment"));
    }

    #[test]
    fn axioms() {
        assert!(axioms_ok("'t' depends on axioms: [propext, Classical.choice, Quot.sound]", "t"));
        assert!(axioms_ok("'t' does not depend on any axioms", "t"));
        assert!(!axioms_ok("'t' depends on axioms: [propext, sorryAx]", "t"));
        assert!(!axioms_ok("", "t"));
    }
}
