//! Roadmap L4 (prerequisite): `==` and `!=` in contracts work on every type.
//! The front end generates a structural equality per compared type; code
//! keeps `==` to Int, Bool and Str.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn contracts_compare_structs_enums_arrays_and_instances() {
    let (code, out, err) = kei(&["run", "tests/speceq/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "4\n5\na\n3\n7\n");
    let (code, _, err) = kei(&["test", "tests/speceq/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("(1000 cases") && !err.contains("no cases"), "{err}");
    // a review shows the contract as written, not the generated function
    let (code, out, err) = kei(&["cert", "tests/speceq/ok.kei"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("ensures result != p") && out.contains("ensures result == t"), "{out}");
    assert!(!out.contains("__eq<"), "{out}");
}

#[test]
fn equality_mistakes_are_reported() {
    let (code, _, err) = kei(&["check", "tests/speceq/err1.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[K0202]") && err.contains("cannot compare Point with Point"), "{err}");
    let (code, _, err) = kei(&["check", "tests/speceq/err2.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[K0226]") && err.contains("`==` on Rose"), "{err}");
    // a wrong contract over arrays gets a counterexample
    let (code, _, err) = kei(&["verify", "tests/speceq/err3.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("counterexample: xs = ["), "{err}");
}
