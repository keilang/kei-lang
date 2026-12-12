//! Roadmap L2: `Option`/`Result` from std/core (usable without an import)
//! and the `?` operator, which the Kei front end lowers into `match`.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn question_mark_passes_errors_on() {
    let (code, out, err) = kei(&["run", "tests/try/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "boom\n42\nerror: not a digit: x\n3\n");
    let (code, _, err) = kei(&["test", "tests/try/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    // the std/core helpers, with an explicit import
    let (code, out, err) = kei(&["run", "tests/try/core.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "7\nnot a digit: x\n42\n3\n");
}

#[test]
fn question_mark_mistakes_are_reported() {
    let cases = [
        ("err1.kei", "`?` can only be applied to the whole value"),
        ("err2.kei", "so the function must return Result<_, E>, but it returns Int"),
        ("err3.kei", "`?` passes on the error Str, but the function returns errors of type Int"),
        ("err4.kei", "`?` needs an Option or a Result, found Int"),
        ("err5.kei", "so the function must return Option<_>"),
    ];
    for (file, msg) in cases {
        let path = format!("tests/try/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains("error[K0225]") && err.contains(msg), "{file}: {err}");
    }
}
