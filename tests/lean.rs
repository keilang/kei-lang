//! Roadmap V6: obligations the solver cannot decide are exported as Lean 4
//! theorems (`kei export-lean`), and a proof checked by Lean counts as
//! `proved(lean)` (ADR 0044).
//!
//! The completion criterion: tests/lean/cube.kei has a nonlinear
//! postcondition that Z3 leaves undecided; tests/lean/lean-cube/Proofs.lean proves
//! it, and `kei cert` reports `proved(lean)+tested`.
//!
//! The tests that run Lean need `KEI_LEAN` (a Lean 4 toolchain directory) or
//! `lake` on the PATH. Without either they print a note and pass, unless
//! `KEI_REQUIRE_LEAN` is set, as it is in CI.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn kei(args: &[&str], lean: bool) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_kei"));
    c.args(args).current_dir(root());
    if !lean {
        // no toolchain: an empty KEI_LEAN points at no lake
        c.env("KEI_LEAN", "/nonexistent-lean");
    }
    let out = c.output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn lean_available() -> bool {
    let ok = std::env::var_os("KEI_LEAN").is_some() || Command::new("lake").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok {
        assert!(std::env::var_os("KEI_REQUIRE_LEAN").is_none(), "KEI_REQUIRE_LEAN is set but no Lean toolchain was found");
        eprintln!("note: no Lean toolchain (KEI_LEAN or lake on the PATH); skipping the Lean check");
    }
    ok
}

/// tests/lean/cube.kei in a fresh directory, with the proofs project when
/// `proofs` is given (its Proofs.lean replaced by that text).
fn scratch(tag: &str, proofs: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kei-lean-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lean-cube")).unwrap();
    std::fs::copy(root().join("tests/lean/cube.kei"), dir.join("cube.kei")).unwrap();
    if let Some(p) = proofs {
        for f in ["lakefile.toml", "lean-toolchain", "KeiObligations.lean"] {
            std::fs::copy(root().join("tests/lean/lean-cube").join(f), dir.join("lean-cube").join(f)).unwrap();
        }
        std::fs::write(dir.join("lean-cube/Proofs.lean"), p).unwrap();
    }
    dir
}

fn proofs() -> String {
    std::fs::read_to_string(root().join("tests/lean/lean-cube/Proofs.lean")).unwrap()
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("{e}: {s}"))
}

fn codes(v: &Value) -> Vec<String> {
    v["diagnostics"].as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap().to_string()).collect()
}

fn path(dir: &Path) -> String {
    dir.join("cube.kei").to_string_lossy().into_owned()
}

#[test]
fn export_writes_the_undecided_obligation() {
    let dir = scratch("export", None);
    let (code, _, err) = kei(&["export-lean", &path(&dir), "--timeout", "1000"], false);
    assert_eq!(code, 0, "{err}");
    let stmts = std::fs::read_to_string(dir.join("lean-cube/KeiObligations.lean")).unwrap();
    let name =
        stmts.lines().find_map(|l| l.strip_prefix("def ")).and_then(|l| l.split_whitespace().next()).expect("a statement").to_string();
    assert!(name.starts_with("cube_diff_postcondition_"), "{stmts}");
    assert!(stmts.contains("Int.tmod (((n_1 * n_1) * n_1) - n_1) (6 : Int)"), "{stmts}");
    // the committed project proves the same statement (its name hashes it)
    assert!(proofs().contains(&format!("theorem {name} ")), "tests/lean/lean-cube/Proofs.lean is out of date: {stmts}");
    let stub = std::fs::read_to_string(dir.join("lean-cube/Proofs.lean")).unwrap();
    assert!(stub.contains(&format!("theorem {name} : KeiObligations.{name} := by\n  sorry")), "{stub}");
    assert!(dir.join("lean-cube/.gitignore").exists());

    // without Lean the obligation stays undecided, and kei says why
    let (code, out, _) = kei(&["verify", &path(&dir), "--json", "--timeout", "1000"], false);
    assert_ne!(code, 0);
    let v = json(&out);
    assert_eq!(codes(&v), ["K0302", "K0307"], "{out}");
    assert_eq!(v["diagnostics"][0]["lean"]["name"], name.as_str());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lean_proof_counts_as_proved_lean() {
    if !lean_available() {
        return;
    }
    let dir = scratch("proved", Some(&proofs()));
    let (code, out, err) = kei(&["cert", &path(&dir), "--timeout", "1000"], true);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    let f = &v["functions"][0];
    assert_eq!(f["name"], "cube_diff");
    assert_eq!(f["level"], "proved(lean)+tested", "{out}");
    assert!(v["trusted_base"].as_array().unwrap().iter().any(|t| t.as_str().unwrap().starts_with("Lean 4 kernel")), "{out}");

    let (code, _, err) = kei(&["verify", &path(&dir), "--timeout", "1000"], true);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("(4/4 obligations, 1 in Lean)"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sorry_and_new_syntax_are_refused() {
    if !lean_available() {
        return;
    }
    let p = proofs();
    let thm = p.find("theorem ").unwrap();
    let head_end = p[thm..].find(":= by").unwrap() + thm + ":= by".len();

    // `sorry` builds, but the theorem is refused, and kei says why
    let dir = scratch("sorry", Some(&format!("{}\n  sorry\n", &p[..head_end])));
    let (code, out, _) = kei(&["verify", &path(&dir), "--json", "--timeout", "1000"], true);
    assert_ne!(code, 0);
    let v = json(&out);
    assert_eq!(codes(&v), ["K0302", "K0307"], "{out}");
    assert!(v["diagnostics"][1]["message"].as_str().unwrap().contains("sorryAx"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);

    // a theorem of another statement, turned into this one by a coercion
    // that hides a `sorry`
    let name = &p[thm + "theorem ".len()..].split_whitespace().next().unwrap().to_string();
    let coerced =
        format!("import KeiObligations\n\ninstance (q : Prop) : Coe True q := ⟨fun _ => sorry⟩\n\ntheorem {name} : True := trivial\n");
    let dir = scratch("coe", Some(&coerced));
    let (code, out, _) = kei(&["verify", &path(&dir), "--json", "--timeout", "1000"], true);
    assert_ne!(code, 0);
    assert_eq!(codes(&json(&out)), ["K0302", "K0307"], "{out}");
    let _ = std::fs::remove_dir_all(&dir);

    // options, new syntax and metaprograms are refused before Lean runs
    let dir = scratch("option", Some(&format!("{}\nset_option maxHeartbeats 0\n{}", &p[..thm], &p[thm..])));
    let (code, out, _) = kei(&["verify", &path(&dir), "--json", "--timeout", "1000"], true);
    assert_ne!(code, 0);
    let v = json(&out);
    assert_eq!(codes(&v), ["K0302", "K0307"], "{out}");
    assert!(v["diagnostics"][1]["message"].as_str().unwrap().contains("`set_option`"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
