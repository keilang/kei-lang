//! Roadmap L1: generic structs, enums and functions. The Kei front end
//! infers type arguments, checks each generic declaration once, and
//! monomorphizes: every instance is verified and compiled on its own.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn generic_programs_are_verified_run_and_tested() {
    let (code, out, err) = kei(&["run", "tests/generics/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "x\n6\n2\na\n-1\n5\n0\n");
    // instances keep their Kei names in test reports
    let (code, _, err) = kei(&["test", "tests/generics/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("`unwrap_or<Int>`") && err.contains("`first<Str>`"), "{err}");
    // generics from another package, instantiated with a local struct
    let (code, out, err) = kei(&["run", "tests/generics/modular", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "8\n4\nkei\n");
    // a generic function that nothing instantiates is not verified, and kei says so
    let (code, _, err) = kei(&["verify", "tests/generics/unused.kei"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("note: generic function `id` is not verified: nothing instantiates it"), "{err}");
    // instances whose names hold `[`, `]` and `,` are proved, not rejected by the solver
    let (code, out, err) = kei(&["run", "tests/generics/payload.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "7\n");
}

#[test]
fn generic_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "K0219", "cannot infer type parameter T of `None`"),
        ("err2.kei", "K0219", "`Option` is generic and needs type arguments"),
        ("err3.kei", "K0219", "`Option` expects 1 type arguments, got 2"),
        ("err4.kei", "K0212", "type `N` has no finite value"),
        ("err5.kei", "K0237", "`==` in code on type parameter `T` needs `T: Eq`"),
        ("err6.kei", "K0202", "nested arrays"),
        ("err7.kei", "K0202", "`deep` makes arrays of T"),
        ("err8.kei", "K0202", "expected Int, found Str"),
        ("err9.kei", "K0202", "`wrap` makes arrays of T, which would be [Int] here"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/generics/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
