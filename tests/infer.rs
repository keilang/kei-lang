//! Roadmap X6: candidate loop invariants. When `kei verify` cannot prove a
//! function with loops, it proposes invariants that it has proved to hold
//! (templates filtered by the loop-head states of the test run, then
//! Houdini with Z3), with a fix when they make the function verify
//! (ADR 0043).
//!
//! The completion criterion: with the loop invariants removed from ten
//! functions in examples/, at least seven get candidates that prove them.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The source with every `invariant` line of function `name` removed.
fn strip_invariants(src: &str, name: &str) -> String {
    let start = src.find(&format!("fn {name}(")).expect("function");
    let end = src[start + 3..]
        .find("\nfn ")
        .or_else(|| src[start + 3..].find("\npub fn "))
        .or_else(|| src[start + 3..].find("\nproperty "))
        .or_else(|| src[start + 3..].find("\nexample "))
        .map(|i| start + 3 + i)
        .unwrap_or(src.len());
    let body: Vec<&str> = src[start..end].lines().filter(|l| !l.trim_start().starts_with("invariant ")).collect();
    let mut body = body.join("\n");
    if src[start..end].ends_with('\n') {
        body.push('\n');
    }
    format!("{}{}{}", &src[..start], body, &src[end..])
}

/// Apply insert-only edits (`col == end_col` on one line), last first.
fn apply(src: &str, edits: &[Value]) -> String {
    let mut lines: Vec<String> = src.split('\n').map(str::to_string).collect();
    let mut es: Vec<&Value> = edits.iter().collect();
    es.sort_by_key(|e| (e["line"].as_u64(), e["col"].as_u64()));
    for e in es.iter().rev() {
        assert_eq!(e["line"], e["end_line"]);
        assert_eq!(e["col"], e["end_col"]);
        let l = &mut lines[e["line"].as_u64().unwrap() as usize - 1];
        let at: usize = l.chars().take(e["col"].as_u64().unwrap() as usize - 1).map(char::len_utf8).sum();
        l.insert_str(at, e["text"].as_str().unwrap());
    }
    lines.join("\n")
}

/// Copy the example (a file, or the package directory of `dir/main.kei`)
/// into a fresh directory, without the invariants of `name`. Returns the
/// path to verify and the file that holds the function.
fn prepare(example: &str, name: &str, tag: &str) -> (String, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("infer-{tag}-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src_path = root().join("examples").join(example);
    let (target, file) = match example.split_once('/') {
        Some((pkg, f)) => {
            for e in std::fs::read_dir(root().join("examples").join(pkg)).unwrap() {
                let e = e.unwrap();
                if e.file_type().unwrap().is_file() {
                    std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
                }
            }
            (dir.display().to_string(), dir.join(f))
        }
        None => (dir.join(example).display().to_string(), dir.join(example)),
    };
    let src = std::fs::read_to_string(&src_path).unwrap();
    std::fs::write(&file, strip_invariants(&src, name)).unwrap();
    (target, file)
}

/// Verify without the invariants; Some(invariants) if a suggestion proves
/// the function and its fix makes `kei verify` pass.
fn suggested(example: &str, name: &str) -> Result<Vec<String>, String> {
    let (target, file) = prepare(example, name, "found");
    let (code, out, err) = kei(&["verify", &target, "--json"]);
    if code == 0 {
        return Err(format!("{name} verifies without invariants: {err}"));
    }
    let v: Value = serde_json::from_str(&out).map_err(|e| format!("{e}: {out}"))?;
    let d = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["suggestion"].is_object() && d["message"].as_str().unwrap_or("").contains(&format!("`{name}`")))
        .ok_or(format!("{name}: no suggestion: {out}"))?;
    if d["suggestion"]["proves"] != true {
        return Err(format!("{name}: the suggestion does not prove it: {}", d["suggestion"]));
    }
    let edits = d["fix"]["edits"].as_array().ok_or(format!("{name}: no fix"))?;
    let src = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, apply(&src, edits)).unwrap();
    let (code, _, err) = kei(&["verify", &target, "--no-suggest"]);
    if code != 0 {
        return Err(format!("{name}: still fails with the fix: {err}"));
    }
    Ok(d["suggestion"]["invariants"].as_array().unwrap().iter().map(|i| i["text"].as_str().unwrap().to_string()).collect())
}

const CASES: [(&str, &str); 10] = [
    ("search.kei", "binary_search"),
    ("search.kei", "max_of"),
    ("search.kei", "reversed"),
    ("ledger.kei", "total"),
    ("strings.kei", "count_digits"),
    ("strings.kei", "first_word"),
    ("verified.kei", "triangle"),
    ("verified.kei", "gcd"),
    ("wc/main.kei", "count"),
    ("webserver/main.kei", "escape"),
];

#[test]
fn removed_invariants_are_found_again() {
    let results: Vec<(&str, Result<Vec<String>, String>)> = std::thread::scope(|s| {
        let hs: Vec<_> = CASES.iter().map(|(ex, name)| (*name, s.spawn(move || suggested(ex, name)))).collect();
        hs.into_iter().map(|(n, h)| (n, h.join().unwrap())).collect()
    });
    let found = results.iter().filter(|(_, r)| r.is_ok()).count();
    let report: Vec<String> = results.iter().map(|(n, r)| format!("{n}: {r:?}")).collect();
    // the roadmap asks for 7 of 10; all 10 are found today, so a drop below
    // 10 is a regression worth looking at
    assert_eq!(found, CASES.len(), "{}", report.join("\n"));
    let get = |n: &str| results.iter().find(|(m, _)| *m == n).unwrap().1.as_ref().unwrap().clone();
    // what has been written so far, and the ensures with the bound replaced by the counter
    assert!(get("reversed").contains(&"forall k in 0..i: ys[k] == xs[len(xs) - 1 - k]".to_string()), "{:?}", get("reversed"));
    assert!(get("triangle").contains(&"s == i * (i - 1) / 2".to_string()), "{:?}", get("triangle"));
    assert!(get("binary_search").contains(&"forall k in 0..lo: xs[k] < key".to_string()), "{:?}", get("binary_search"));
}

#[test]
fn wrong_code_gets_no_suggestion() {
    // `countdown` steps past zero: no invariant can prove it
    let (_, out, _) = kei(&["verify", "examples/bugs.kei", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    for d in v["diagnostics"].as_array().unwrap() {
        assert!(d["suggestion"].is_null(), "{d}");
    }
}

#[test]
fn suggestions_are_rendered_and_can_be_turned_off() {
    let (target, _) = prepare("verified.kei", "gcd", "render");
    let (_, _, err) = kei(&["verify", &target]);
    assert!(err.contains("suggested loop invariants (proved to hold; with them `gcd` verifies):"), "{err}");
    assert!(err.contains("invariant 0 <= y"), "{err}");
    assert!(err.contains("fix: add the loop invariant"), "{err}");
    let (_, _, err) = kei(&["verify", &target, "--no-suggest"]);
    assert!(!err.contains("suggested loop invariants"), "{err}");
}

/// The suggestion (whether it proves the function, and its invariants) of
/// `kei verify --json` on `target`, with the verifier chosen by `rust`.
fn suggestion_with(target: &str, rust: bool) -> Vec<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_kei"))
        .args(["verify", target, "--json"])
        .env("KEI_RUST_VERIFY", if rust { "1" } else { "0" })
        .env("KEI_NO_CACHE", "1")
        .current_dir(root())
        .output()
        .expect("run kei");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["diagnostics"].as_array().unwrap().iter().filter(|d| d["suggestion"].is_object()).map(|d| d["suggestion"].clone()).collect()
}

#[test]
fn kei_and_rust_verifiers_suggest_the_same_invariants() {
    // compiler/verify proves the candidates (ADR 0068): it adds each, sent
    // as text, to its loop, and reports its failures at its own position
    for (ex, name) in
        [("search.kei", "binary_search"), ("search.kei", "reversed"), ("verified.kei", "triangle"), ("strings.kei", "count_digits")]
    {
        let (target, _) = prepare(ex, name, "same");
        let kei = suggestion_with(&target, false);
        assert!(!kei.is_empty(), "{name}: no suggestion");
        assert_eq!(kei, suggestion_with(&target, true), "{name}");
    }
}
