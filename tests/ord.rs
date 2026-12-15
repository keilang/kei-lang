//! Roadmap L7: the constraints `Eq` and `Ord`, which types have by their
//! structure (ADR 0052), and the proved sort of std/arrays.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn ordered_types_are_compared_and_sorted() {
    // `run --strict` proves every function first: the comparisons, and
    // `sort`/`sort_by_key` (sorted and a permutation) for each instance
    let (code, out, err) = kei(&["run", "tests/ord/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, EXPECTED, "{err}");
    let (code, out, err) = kei(&["verify", "tests/ord/ok.kei", "--json"]);
    assert_eq!(code, 0, "{err}");
    for inst in [
        "sort<Int>",
        "sort<Str>",
        "sort<F64>",
        "sort<Bool>",
        "sort<Level>",
        "sort<Score>",
        "sort_by_key<Person,Int>",
        "sort_by_key<Person,Str>",
    ] {
        assert!(out.contains(&format!("\"std/arrays.{inst}")), "{inst}: {out}");
    }
    // the generated comparisons are tested against their contracts too
    let (code, _, err) = kei(&["test", "tests/ord/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
}

const EXPECTED: &str = "10\napricot\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n[1, 1, 2, 3]\napp apple fig pear\ntrue\n4\nfalse\n-1.0\nfalse\nbo kei ada\nada\n";

#[test]
fn constraint_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "K0237", "`<` on type parameter `T` needs `T: Ord`"),
        ("err2.kei", "K0237", "`==` in code on type parameter `T` needs `T: Eq`"),
        ("err3.kei", "K0238", "calling `arrays.sort` with T = Account needs `Ord`, which `Account` does not declare"),
        ("err4.kei", "K0238", "`==` in code needs `Eq`, which `Bag` does not have"),
        ("err5.kei", "K0239", "`Bag` declares `Ord`, but its part of type `[Int]` has no order"),
        ("err6.kei", "K0239", "`Eq` is not declared"),
        ("err7.kei", "K0239", "unknown constraint `Default`"),
        ("err8.kei", "K0239", "`Tree` declares `Ord`, but a recursive type has no order"),
        ("err9.kei", "K0238", "`<` needs `Ord`, and arrays have no order"),
        ("err10.kei", "K0239", "a type's parameters take no constraints"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/ord/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
