//! Roadmap L7b: the constraint `Show`, which a struct or enum declares, and
//! `to_str` of any type with it, which writes the value as a Kei literal.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn values_show_as_literals() {
    // `run --strict` proves every function first, the generated ones included
    let (code, out, err) = kei(&["run", "tests/show/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    let want = [
        "42",
        r#""a\"b\\c\nd""#,
        "true",
        "1.5",
        "18446744073709551615",
        "Point { x: 1, y: -2 }",
        r#"Label { name: "k", alt: None, on: false }"#,
        r#"Label { name: "k", alt: Some("v"), on: true }"#,
        "Empty {}",
        "Circle(Point { x: 0, y: 0 }, 3)",
        "Dot",
        r#"Named("n")"#,
        r#"Pair { a: Some(1), b: "z" }"#,
        r#"Err("no")"#,
        "[Some(1), None]",
    ];
    assert_eq!(out, want.join("\n") + "\n", "{err}");
}

#[test]
fn proofs_see_only_a_string() {
    // the generated function is seen through its (empty) contract: a wide
    // struct verifies at once, and the format is not part of any proof
    let (code, out, err) = kei(&["run", "tests/show/wide.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "Rec { f0: 0, f1: 1, \n", "{err}");
}

#[test]
fn show_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "K0238", "`to_str` needs `Show`, which `Secret` does not declare"),
        ("err2.kei", "K0239", "`Outer` declares `Show`, but its part of type `Inner` does not declare `Show`"),
        ("err3.kei", "K0202", "`to_str` in a specification (a contract, `assert` or invariant) takes an `Int`, found `Str`"),
        ("err4.kei", "K0237", "`to_str` on type parameter `T` needs `T: Show`"),
        ("err5.kei", "K0238", "`to_str` needs `Show`, and arrays have no `Show`"),
        ("err6.kei", "K0239", "`Tree` declares `Show`, but a recursive type has no `Show`"),
        ("err7.kei", "K0239", "`S` declares `Show`, but its part of type `Box<Secret>` has no `Show`"),
        ("err8.kei", "K0239", "`Show` is declared twice on `Q`"),
        ("err9.kei", "K0205", "function name `__show_u64` starts with `__`"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/show/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
