//! Roadmap R2: the verifier written in Kei (compiler/verify) must produce
//! exactly the obligations of the Rust verifier. `kei __vcs PATH` writes
//! what src/verify.rs generates for each function (declarations, facts,
//! verification conditions, and what is left of each condition after its
//! goal is simplified and its facts pruned, before solving); `kei __vcs --kei
//! PATH` writes what compiler/verify generates. Every function must be
//! identical, line for line; one the port does not handle would be
//! `(skip NAME "reason")`, and there must be none. `kei __vcs --smt` writes
//! the solver scripts made from them (the fast pass's chunks and the exact
//! pass's queries), which must be identical too. `kei __vcs --verdicts
//! --kei` verifies with compiler/verify driving Z3 itself; its verdicts
//! must be those of src/verify.rs.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

fn vcs(kei: &str, root: &Path, path: &str, mode: &str, port: bool) -> Option<String> {
    let mut cmd = Command::new(kei);
    cmd.current_dir(root).arg("__vcs");
    cmd.args(mode.split_whitespace());
    if port {
        cmd.arg("--kei");
    }
    let out = cmd.arg(path).output().expect("run kei");
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The output of each function, by name, in order.
fn blocks(text: &str) -> Vec<(String, Vec<&str>)> {
    let mut out: Vec<(String, Vec<&str>)> = Vec::new();
    for l in text.lines() {
        let head = l.strip_prefix("(fn ").or_else(|| l.strip_prefix("(skip ")).or_else(|| l.strip_prefix(";; fn "));
        let probe = l.strip_prefix("(probe ").or_else(|| l.strip_prefix("(mutant "));
        match head.or(probe) {
            Some(rest) => {
                let name: String = match probe {
                    // a probe is named by its function and kind
                    Some(p) => p.trim_end_matches(')').to_string(),
                    None => rest.chars().take_while(|c| *c != ' ' && *c != ')').collect(),
                };
                out.push((name, vec![l]));
            }
            None => {
                if let Some(b) = out.last_mut() {
                    b.1.push(l);
                }
            }
        }
    }
    out
}

fn paths(root: &Path) -> Vec<String> {
    let mut v = Vec::new();
    let list = |dir: &str| -> Vec<std::path::PathBuf> {
        let mut xs: Vec<_> = std::fs::read_dir(root.join(dir)).unwrap().map(|e| e.unwrap().path()).collect();
        xs.sort();
        xs
    };
    let rel = |p: &Path| p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
    for p in list("examples") {
        if p.is_dir() || p.extension().is_some_and(|e| e == "kei") {
            v.push(rel(&p));
        }
    }
    for p in list("std") {
        v.push(rel(&p));
    }
    for d in list("tests") {
        if d.is_dir() {
            for p in list(&rel(&d)) {
                if p.extension().is_some_and(|e| e == "kei") {
                    v.push(rel(&p));
                }
            }
        }
    }
    v
}

#[test]
fn kei_verifier_generates_the_same_obligations() {
    let same = compare("");
    assert!(same >= 4950, "only {same} functions compared");
}

#[test]
fn kei_verifier_writes_the_same_solver_scripts() {
    let same = compare("--smt");
    assert!(same >= 4950, "only {same} functions compared");
}

/// The scripts of a run of `kei verify --stability`: the same seeds and the
/// same reordered facts.
#[test]
fn kei_verifier_writes_the_same_perturbed_scripts() {
    let same = compare("--smt --seed 7");
    assert!(same >= 4950, "only {same} functions compared");
}

/// The contract probes of `kei verify --spec-check` (vacuity, trivial and
/// unsatisfiable `ensures`, and whether the contract decides the result).
#[test]
fn kei_verifier_generates_the_same_probes() {
    let same = compare("--probes");
    assert!(same >= 2100, "only {same} probes compared");
}

/// The mutants of `kei verify --spec-check`: the same sites, the same
/// changes and the same obligations of each mutated body.
#[test]
fn kei_verifier_generates_the_same_mutants() {
    let same = compare("--mutants");
    assert!(same >= 2800, "only {same} mutants compared");
}

/// Verdicts, with the values of each counterexample, take a solver run per
/// obligation, so they are compared on a sample: the examples (proved,
/// failing and tested functions alike), the examples' assertions that
/// contradict or do not decide the contracts, failing protocol actions, the
/// standard library's strings, counterexamples of every kind of value, an
/// undecided obligation stated in Lean and a hidden opaque definition.
#[test]
fn kei_verifier_reaches_the_same_verdicts() {
    let kei = env!("CARGO_BIN_EXE_kei");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sample: Vec<String> = paths(root).into_iter().filter(|p| p.starts_with("examples/") && p.ends_with(".kei")).collect();
    for p in [
        "tests/example/contradicts.kei",
        "tests/example/undecided.kei",
        "tests/protocol/action_fails.kei",
        "std/strings",
        "tests/ord/ok.kei",
        "tests/counterexample/values.kei",
        "tests/lean/cube.kei",
        "tests/modular/hidden.kei",
    ] {
        sample.push(p.to_string());
    }
    let verdicts = |p: &str, port: bool| {
        let mut cmd = Command::new(kei);
        cmd.current_dir(root).args(["__vcs", "--verdicts"]);
        if port {
            cmd.arg("--kei");
        }
        let out = cmd.arg(p).output().expect("run kei");
        assert!(out.status.success(), "{p}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let results: Vec<(String, String, String)> = std::thread::scope(|s| {
        let hs: Vec<_> = sample.iter().map(|p| s.spawn(move || (p.clone(), verdicts(p, false), verdicts(p, true)))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut functions = 0;
    for (p, rust, port) in &results {
        assert_eq!(rust, port, "{p}: the verdicts differ");
        functions += rust.lines().count();
    }
    assert!(functions >= 60, "only {functions} functions compared");
    assert!(results.iter().any(|r| r.1.contains(" failed ")), "no failing function in the sample");
}

/// Compares the Rust and Kei outputs of every program; the number of
/// identical functions.
fn compare(mode: &str) -> usize {
    let kei = env!("CARGO_BIN_EXE_kei");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let all = paths(root);
    let results: Vec<(String, Option<String>, Option<String>)> = std::thread::scope(|s| {
        let chunks: Vec<&[String]> = all.chunks(all.len().div_ceil(4).max(1)).collect();
        let hs: Vec<_> = chunks
            .into_iter()
            .map(|c| {
                s.spawn(move || {
                    c.iter().map(|p| (p.clone(), vcs(kei, root, p, mode, false), vcs(kei, root, p, mode, true))).collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let (mut same, mut skipped) = (0usize, 0usize);
    let mut reasons: HashMap<String, usize> = HashMap::new();
    let mut bad = Vec::new();
    for (path, rust, port) in &results {
        // programs with errors have no obligations
        let Some(rust) = rust else { continue };
        let Some(port) = port else {
            bad.push(format!("{path}: compiler/verify failed"));
            continue;
        };
        let (r, k) = (blocks(rust), blocks(port));
        let rn: Vec<&String> = r.iter().map(|b| &b.0).collect();
        let kn: Vec<&String> = k.iter().map(|b| &b.0).collect();
        if rn != kn {
            bad.push(format!("{path}: the functions differ: {rn:?} / {kn:?}"));
            continue;
        }
        for ((name, rl), (_, kl)) in r.iter().zip(&k) {
            if kl[0].starts_with("(skip ") {
                skipped += 1;
                *reasons.entry(kl[0].splitn(3, ' ').nth(2).unwrap_or("").to_string()).or_default() += 1;
            } else if rl == kl {
                same += 1;
            } else {
                let at = rl.iter().zip(kl).position(|(a, b)| a != b).unwrap_or(rl.len().min(kl.len()));
                bad.push(format!(
                    "{path}: `{name}` differs at line {at}:\n  rust: {}\n  kei:  {}",
                    rl.get(at).unwrap_or(&"<end>"),
                    kl.get(at).unwrap_or(&"<end>")
                ));
            }
        }
    }
    let mut top: Vec<_> = reasons.into_iter().collect();
    top.sort_by_key(|b| std::cmp::Reverse(b.1));
    eprintln!("identical: {same}, not ported yet: {skipped}");
    for (r, n) in top.iter().take(10) {
        eprintln!("  {n} {r}");
    }
    assert!(bad.is_empty(), "{} difference(s):\n{}", bad.len(), bad.join("\n"));
    // every function is ported (R2d): a change to the Rust generator must
    // come with the same change to compiler/verify
    assert!(skipped == 0, "{skipped} function(s) not ported");
    same
}

/// `kei verify` proves with compiler/verify (ADR 0068) and keifront reports
/// the package (ADR 0071): none of it falls back to src/verify.rs, and the
/// report is the one src/verify.rs makes (`KEI_RUST_VERIFY=1`).
#[test]
fn kei_verify_uses_the_kei_verifier() {
    let kei = env!("CARGO_BIN_EXE_kei");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |rust: bool| {
        let mut cmd = Command::new(kei);
        cmd.current_dir(root).env("KEI_NO_CACHE", "1").env("KEI_TRACE", "1").args(["verify", "--json", "tests/counterexample/values.kei"]);
        if rust {
            cmd.env("KEI_RUST_VERIFY", "1");
        }
        let out = cmd.output().expect("run kei");
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (port, trace) = run(false);
    let (rust, _) = run(true);
    // keifront proves and reports the package itself (R6d6): no function
    // goes to src/verify.rs through `kei __verify-rest`
    assert!(trace.contains("1 packages, 1 reported by keifront"), "{trace}");
    assert_eq!(port, rust);
}
