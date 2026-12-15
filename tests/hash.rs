//! Roadmap L7b: the constraint `Hash`, which types have by their structure
//! like `Eq`, `hash_of`, the order of `Option`, and the proved hash map of
//! std/hashmap for keys of any type with `Hash`.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn hashes_and_option_order() {
    // `run --strict` proves every function first, the generated hashes
    // included
    let (code, out, err) = kei(&["run", "tests/hash/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "true\n".repeat(7), "{err}");
    let (code, _, err) = kei(&["test", "tests/hash/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn maps_with_any_hashable_key() {
    // every operation of std/hashmap is proved for Str, struct and enum keys
    let (code, out, err) = kei(&["verify", "tests/hashmap", "--json"]);
    assert_eq!(code, 0, "{err}");
    for inst in ["put<Str,Int>", "remove<Point,Str>", "set_add<Color>", "insert_new<Color,Bool>", "insert_new<Label,Int>"] {
        assert!(out.contains(&format!("\"std/hashmap.{inst}")), "{inst}: {out}");
    }
    let (code, out, err) = kei(&["run", "tests/hashmap", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "3\ntrue\ntrue\ntrue\nfalse\ntrue\n2\n2\ntrue\n", "{err}");
}

#[test]
fn hash_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "K0237", "`hash_of` on type parameter `T` needs `T: Hash`"),
        ("err2.kei", "K0238", "`hash_of` needs `Hash`, which `F64` does not have"),
        ("err3.kei", "K0238", "`hash_of` needs `Hash`, and arrays have no hash"),
        ("err4.kei", "K0239", "`Hash` is not declared"),
        ("err5.kei", "K0238", "calling `hashmap.new` with K = Reading needs `Hash`, which `Reading` does not have"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/hash/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
