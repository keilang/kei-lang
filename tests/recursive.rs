//! Roadmap L3: recursive types and recursive spec functions. Recursive
//! payloads are boxed by the front end, the verifier reasons about them with
//! recursive definitions, `decreases` can name a value of a recursive type,
//! and property-based tests generate recursive values of bounded depth.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn recursive_programs_are_verified_run_and_tested() {
    // a binary search tree whose insert and contains are proved against recursive specs
    let (code, out, err) = kei(&["run", "tests/recursive/bst.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "true\nfalse\n");
    // recursion through Option and through a struct that holds an enum
    let (code, out, err) = kei(&["run", "tests/recursive/shapes.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "2\n2\n");
    // a generic recursive enum and a generic recursive spec, one instance per element type
    let (code, out, err) = kei(&["run", "tests/recursive/list.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "2\n1\n");
    // recursion through an array of the recursive type, bounded by fuel
    let (code, out, err) = kei(&["run", "tests/recursive/arrays.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "3\n");
    // the test harness builds recursive values and checks the contracts on them
    for file in ["tests/recursive/bst.kei", "tests/recursive/shapes.kei", "tests/recursive/list.kei"] {
        let (code, _, err) = kei(&["test", file, "--strict"]);
        assert_eq!(code, 0, "{file}: {err}");
        assert!(err.contains("(1000 cases") && !err.contains("no cases"), "{file}: {err}");
    }
}

#[test]
fn recursive_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "K0212", "type `Dir` has no finite value"),
        ("err2.kei", "K0215", "recursive function `len_of` needs a `decreases` clause"),
        ("err4.kei", "K0212", "type `Loop` has no finite value"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/recursive/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
    // a recursive call on a value that is not smaller does not verify
    let (code, _, err) = kei(&["verify", "tests/recursive/err3.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("`decreases` of `walk` gets smaller") && err.contains("verification failed"), "{err}");
}
