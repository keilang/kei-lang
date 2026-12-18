//! What replaced the comparisons with the Rust implementation (roadmap R6e3,
//! ADR 0072): the obligations of the example programs, recorded, and the
//! unsound programs, which must never be proved.
//!
//! The comparisons (tests/verify_port.rs, codegen_port.rs, cli_port.rs) ran
//! one last time before they were removed: every function, program and
//! command gave the same output in both implementations.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut xs: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    xs.sort();
    xs
}

/// The example programs: each `.kei` file and package directory of examples/.
fn examples() -> Vec<String> {
    sorted(&root().join("examples"))
        .iter()
        .filter(|p| p.is_dir() || p.extension().is_some_and(|e| e == "kei"))
        .map(|p| p.strip_prefix(root()).unwrap().to_string_lossy().into_owned())
        .collect()
}

/// The obligations of `path` as `kei __vcs --kei` generates them: for each
/// function, its name, then the kind and position of each obligation (the
/// goals themselves are not recorded: they change with every rewording of
/// the encoding, while losing an obligation is what makes a verifier unsound).
fn obligations(path: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(["__vcs", "--kei", path]).current_dir(root()).output().unwrap();
    assert!(out.status.success(), "{path}: {}", String::from_utf8_lossy(&out.stderr));
    let mut o = format!("== {path}\n");
    // the standard library's functions are proved with std itself
    let mut own = false;
    for l in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(name) = l.strip_prefix("(fn ") {
            own = !name.starts_with("std/");
            if own {
                o.push_str(&format!("fn {}\n", name.trim_end_matches(')')));
            }
        } else if let Some(skip) = l.strip_prefix("(skip ") {
            panic!("{path}: not generated: {skip}");
        } else if let Some(rest) = l.strip_prefix("(vc \"").filter(|_| own) {
            // (vc "KIND" L:C (ids) GOAL)
            let (kind, rest) = rest.split_once('"').unwrap();
            let at = rest.trim_start().split(' ').next().unwrap();
            o.push_str(&format!("  {kind} {at}\n"));
        }
    }
    o
}

#[test]
fn examples_have_the_recorded_obligations() {
    let want: String = examples().iter().map(|p| obligations(p)).collect();
    let path = root().join("tests/golden/obligations.txt");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(want.lines().filter(|l| l.starts_with("  ")).count() > 400, "too few obligations:\n{want}");
    if got != want {
        let diff: Vec<String> = diff_lines(&got, &want);
        panic!(
            "the obligations of the examples changed (tests/golden/obligations.txt; if the change is intended, \
             rewrite it with `KEI_REGEN=1 cargo test --test golden` and explain it in the pull request):\n{}",
            diff.join("\n")
        );
    }
}

/// The lines only in `old` (-) or only in `new` (+), in order.
fn diff_lines(old: &str, new: &str) -> Vec<String> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let mut out = Vec::new();
    for l in &a {
        if !b.contains(l) {
            out.push(format!("- {l}"));
        }
    }
    for l in &b {
        if !a.contains(l) {
            out.push(format!("+ {l}"));
        }
    }
    out.truncate(200);
    out
}

/// Every program under tests/sound and tests/sound_opaque has a bug that an
/// earlier verifier missed (each is described at the top of its file): none
/// may ever have all its functions proved.
#[test]
fn unsound_programs_are_never_proved() {
    let mut files = Vec::new();
    for d in ["tests/sound", "tests/sound_opaque"] {
        files.extend(sorted(&root().join(d)).into_iter().filter(|p| p.extension().is_some_and(|e| e == "kei")));
    }
    assert!(files.len() >= 10, "{files:?}");
    for f in &files {
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(["verify", "--json"])
            .arg(f)
            .env("KEI_NO_CACHE", "1")
            .current_dir(root())
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        // some function is not proved (a property may be left to testing)
        let unproved = v["functions"].as_array().unwrap().iter().filter(|g| g["status"] != "proved").count();
        assert!(unproved > 0, "{}: every function proved: {v}", f.display());
    }
}
