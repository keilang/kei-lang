//! Roadmap L6: function values. A function that takes a function is copied
//! for each function passed to it, and a function literal becomes a
//! function of its own that receives its captured values (ADR 0028).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn literals_and_named_functions_are_proved_and_run() {
    let (code, out, err) = kei(&["verify", "tests/closures/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = out + &err;
    // each copy is named after the function passed to it
    for name in [
        "apply@lambda_40_23",
        "twice@double",
        "std/arrays.map<Int,Int>@lambda_43_32",
        "std/arrays.filter<Item>@cheap",
        "std/arrays.fold<Item,Int>@lambda_49_39",
    ] {
        assert!(out.contains(&format!("proved   function `{name}`")), "{name}: {out}");
    }
    let (code, out, err) = kei(&["run", "tests/closures/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "5\n20\n[1, 4, 9, 16, 25]\n[1, 3, 5]\ntrue\ncup\n200\n[false, true]\n");
    let (code, out, err) = kei(&["test", "tests/closures/ok.kei", "--strict", "-n", "200"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn a_literal_must_establish_its_own_requires() {
    // the literal is verified on its own for every value of its parameters
    // and captures that its `requires` allows
    let (code, out, err) = kei(&["verify", "tests/closures/overflow.kei"]);
    let out = out + &err;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("in `lambda_8_32`: cannot prove integer overflow"), "{out}");
    // and callers must establish it: `pre(f, x)` in `map`'s `requires`
    assert!(out.contains("precondition of `std/arrays.map<Int,Int>@lambda_10_29`"), "{out}");
}

#[test]
fn misused_function_values_are_reported() {
    let cases = [
        ("err1.kei", "K0227", "a function literal can only be passed as an argument"),
        ("err2.kei", "K0227", "a function type can only be the type of a parameter"),
        ("err3.kei", "K0209", "a function literal cannot use the capability `io`"),
        ("err4.kei", "K0228", "`loop` is passed as a function value and calls itself through it"),
        ("err5.kei", "K0208", "`pre` can only be used in specifications"),
        ("err6.kei", "K0227", "`id` cannot be passed as a function value"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/closures/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}
