//! Roadmap C1: structured concurrency. `scope s { ... }` runs the calls
//! started with `s.spawn(f, x)` as tasks on a pool of threads; every task
//! has finished when the block ends. A task runs a pure function on values
//! moved to it, so the verifier reads `s.spawn(f, x)` as the call `f(x)`
//! (ADR 0031).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn tasks_are_proved_as_calls_and_run_in_parallel() {
    let (code, out, err) = kei(&["verify", "tests/scope/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = out + &err;
    for name in ["total", "first_error", "cancelled", "std/arrays.par_map<Int,Int>@sq"] {
        assert!(out.contains(&format!("proved   function `{name}`")), "{name}: {out}");
    }
    let (code, out, err) = kei(&["run", "tests/scope/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "15\nn:0 n:1 n:2 \nok 2 4\nbad 3\ntrue\n[1, 4, 9, 16, 25, 36, 49, 64, 81, 100]\n");
    // property tests run the tasks where they are awaited
    let (code, out, err) = kei(&["test", "tests/scope/ok.kei", "--strict", "-n", "100"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn injected_failures_cancel_and_every_scope_ends() {
    let (code, out, err) = kei(&["run", "tests/scope/inject.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    // every task either ran (with the result of the call) or was cancelled
    // before it started, and the program ends
    assert!(out.starts_with("tasks 20000 errors 4000 wrong 0\n"), "{out}");
}

#[test]
fn misused_scopes_and_tasks_are_reported() {
    let cases = [
        ("err1.kei", "`s.spawn(...)` must be the value of a `let` or a statement of its own"),
        ("err2.kei", "the task `t` can only be awaited"),
        ("err3.kei", "`bump` cannot run as a task"),
        ("err4.kei", "the scope `s` cannot be used as a value"),
        ("err5.kei", "only a task can be awaited"),
        ("err6.kei", "the first argument of `s.spawn` must name a function"),
        ("err7.kei", "a task is bound with `let`, not `var`"),
        ("err8.kei", "`spawn` needs a scope"),
        // roadmap C3: a task without a handle returns nothing, one with a handle returns a value
        ("err9.kei", "`count` returns a value: a task started without a handle returns nothing"),
        ("err10.kei", "`log` returns nothing: a task bound with `let` must return a value"),
    ];
    for (file, msg) in cases {
        let path = format!("tests/scope/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains("K0229") && err.contains(msg), "{file}: {err}");
    }
}
