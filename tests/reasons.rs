//! Roadmap D7: a code that covers several kinds of error gives each kind a
//! stable `reason` in the JSON diagnostic (ADR 0058). The names are listed
//! in src/diag.rs (`REASONS`) and set by the Kei front end.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn check_json(file: &str) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(["check", file, "--json"]).current_dir(root()).output().unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{file}: {e}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// The reasons `kei explain CODE` lists.
fn explained(code: &str) -> BTreeSet<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(["explain", code]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines().filter_map(|l| l.strip_prefix("  ")).filter_map(|l| l.split(':').next()).map(String::from).collect()
}

#[test]
fn every_reason_the_front_end_sets_is_listed_and_explained() {
    // the reasons in compiler/check: errr(&c, "CODE", "reason", ...) and errq(...)
    let src = std::fs::read_to_string(root().join("compiler/check/check.kei")).unwrap();
    let mut used = BTreeSet::new();
    for part in src.split("errr(&c, \"").chain(src.split("errq(&c, \"")).skip(1) {
        let mut it = part.split('"');
        let code = it.next().unwrap();
        let reason = it.nth(1).unwrap();
        if code.starts_with('K') && !reason.is_empty() {
            used.insert((code.to_string(), reason.to_string()));
        }
    }
    assert!(used.len() >= 14, "{used:?}");
    for (code, reason) in &used {
        assert!(explained(code).contains(reason), "{code} {reason} is not in REASONS / `kei explain`");
    }
    // and every listed reason is set somewhere
    for code in ["K0208", "K0229"] {
        for r in explained(code) {
            assert!(used.contains(&(code.to_string(), r.clone())), "{code} {r} is listed but never set");
        }
    }
}

#[test]
fn scope_and_channel_errors_carry_their_reason() {
    for (file, reason) in [
        ("tests/chan/err1.kei", "channel_direction"),
        ("tests/chan/err2.kei", "binding"),
        ("tests/chan/err4.kei", "used_as_value"),
        ("tests/chan/err6.kei", "used_as_value"),
        ("tests/chan/err7.kei", "channel_lifetime"),
        ("tests/chan/err8.kei", "task_function"),
        ("tests/chan/err13.kei", "select_arm"),
        ("tests/chan/err20.kei", "channel_lifetime"),
    ] {
        let v = check_json(file);
        let d = v["diagnostics"].as_array().unwrap().iter().find(|d| d["code"] == "K0229").unwrap_or_else(|| panic!("{file}: {v}"));
        assert_eq!(d["reason"], reason, "{file}: {d}");
    }
    // every K0229 and K0208 the error files produce has a reason
    let mut n = 0;
    for dir in ["tests/chan", "tests/scope", "tests/ui"] {
        for e in std::fs::read_dir(root().join(dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().map(|x| x != "kei").unwrap_or(true) {
                continue;
            }
            let rel = p.strip_prefix(root()).unwrap_or(Path::new("")).to_str().unwrap().to_string();
            let v = check_json(&rel);
            for d in v["diagnostics"].as_array().into_iter().flatten() {
                if d["code"] == "K0229" || d["code"] == "K0208" {
                    n += 1;
                    assert!(d["reason"].is_string(), "{rel}: {d}");
                }
            }
        }
    }
    assert!(n >= 10, "only {n} diagnostics");
}
