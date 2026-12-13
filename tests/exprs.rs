//! `if` expressions, matches on Bool and `[]` typed by where it is used
//! (added for roadmap L4: a hash defined by a recursive spec fn needs a
//! conditional, and a generic map starts from empty arrays of its value type).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn if_expressions_bool_matches_and_typed_empty_arrays() {
    let (code, out, err) = kei(&["run", "tests/exprs/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "55\n9\n1\n2\n");
    let (code, _, err) = kei(&["test", "tests/exprs/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    // a review shows the contract as written
    let (_, out, _) = kei(&["cert", "tests/exprs/ok.kei"]);
    assert!(out.contains("ensures result == if b { 1 } else { 0 }"), "{out}");
}

#[test]
fn mistakes_are_reported() {
    // an `if` expression needs both branches (a syntax error, so the file is
    // written here: `kei fmt --check .` would refuse it in the repository)
    let dir = std::env::temp_dir().join(format!("kei-exprs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("noelse.kei");
    std::fs::write(&f, "fn f(x: Int) -> Int {\n    return if x > 0 { 1 }\n}\n\nfn main() {}\n").unwrap();
    let (code, _, err) = kei(&["check", f.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[K0110]") && err.contains("an `if` expression needs both branches"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
    let cases = [
        ("err2.kei", "K0214", "non-exhaustive match on Bool"),
        ("err3.kei", "K0202", "can only match on an enum or Bool, found Int"),
        ("err4.kei", "K0202", "empty array literal has no element type"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/exprs/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
