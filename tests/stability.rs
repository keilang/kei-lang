//! Roadmap V1: `kei verify --stability N` proves every function N times under
//! different solver seeds and fact orders and reports results that change.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn proved_functions_are_stable_across_seeds() {
    let (code, out, err) = kei(&["verify", "examples/verified.kei", "--stability", "3", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("json");
    assert_eq!(v["runs"], 3);
    assert_eq!(v["ok"], true);
    let fns = v["functions"].as_array().unwrap();
    assert!(fns.len() >= 3, "{out}");
    for f in fns {
        assert_eq!(f["proved_runs"], 3, "{f}");
        assert_eq!(f["status"], "stable", "{f}");
    }
    let (code, _, err) = kei(&["verify", "examples/verified.kei", "--stability", "2"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("every result was the same in every run"), "{err}");
}

#[test]
fn a_function_that_never_proves_fails_the_measurement() {
    let (code, out, err) = kei(&["verify", "tests/fixed/err2.kei", "--stability", "2", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("json");
    assert_eq!(v["ok"], false);
    let f = &v["functions"][0];
    assert_eq!(f["name"], "f");
    assert_eq!(f["status"], "failed");
    assert_eq!(f["proved_runs"], 0);
}
