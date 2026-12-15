//! Roadmap V5: modular verification. An `opaque spec fn` hides its
//! definition until `reveal`, and a `lemma fn` is a ghost function whose
//! `ensures` callers may assume; it is erased from the program (ADR 0036).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn opaque_functions_and_lemmas_are_proved_and_run() {
    let (code, out, err) = kei(&["verify", "tests/modular/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = out + &err;
    for name in ["first_is_smallest", "pass_on", "triangle", "main"] {
        assert!(out.contains(&format!("proved   function `{name}`")), "{name}: {out}");
    }
    assert!(out.contains("proved   lemma `sum_formula`"), "{out}");
    let (code, out, err) = kei(&["run", "tests/modular/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "1\n55\n");
    let (code, out, err) = kei(&["test", "tests/modular/ok.kei", "--strict", "-n", "100"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn lemmas_and_reveals_leave_no_trace_in_the_program() {
    let bin = std::env::temp_dir().join(format!("kei-modular-{}", std::process::id()));
    let (code, out, err) = kei(&["build", "tests/modular/ok.kei", "--emit-c", "-o", bin.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    // --emit-c keeps the C next to the binary as OUT.c
    let c = format!("{}.c", bin.display());
    let src = std::fs::read_to_string(&c).expect("read C");
    let _ = std::fs::remove_file(&c);
    let _ = std::fs::remove_file(&bin);
    assert!(src.contains("triangle"), "the program itself is kept");
    assert!(!src.contains("sum_formula"), "the lemma must be erased");
}

#[test]
fn a_hidden_definition_is_named_in_the_hint() {
    let (code, out, err) = kei(&["verify", "tests/modular/hidden.kei"]);
    let out = out + &err;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("in `hidden`: cannot prove postcondition"), "{out}");
    assert!(
        out.contains("hint: the definition of the opaque spec fn `strict` is hidden here; if the proof needs it, add `reveal strict` before this point"),
        "{out}"
    );
}

#[test]
fn misused_opaque_functions_and_lemmas_are_reported() {
    let cases = [
        ("err1.kei", "K0209", "cannot bind a value of type () to a variable"),
        ("err2.kei", "K0202", "`reveal` needs an opaque spec fn, but `small` is not one"),
        ("err3.kei", "K0215", "opaque spec fn `down` cannot be recursive"),
        ("err4.kei", "K0213", "lemma fn `answer` must take data only and return nothing"),
        ("err5.kei", "K0215", "recursive function `forever` needs a `decreases` clause"),
        ("err6.kei", "K0209", "must be pure and cannot take capabilities"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/modular/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
}

// stage0 cannot read `opaque`, so this lives here rather than in tests/examples.rs
#[test]
fn soundness_opaque_results_have_no_range() {
    let f = "tests/sound_opaque/opaque_return_range.kei";
    let (code, out, err) = kei(&["verify", f]);
    assert_eq!(code, 1, "unsound proof of {f}: {out}{err}");
    assert!(err.contains("in `bad`: cannot prove postcondition"), "{f}: {err}");
}

#[test]
fn soundness_if_merge_guards_opaque_applications() {
    for f in [
        "tests/sound_opaque/opaque_int_merge_leak.kei",
        "tests/sound_opaque/opaque_f64_merge_leak.kei",
        "tests/sound_opaque/opaque_loop_merge_leak.kei",
    ] {
        let (code, out, err) = kei(&["verify", f, "--no-replay", "--no-suggest"]);
        assert_eq!(code, 1, "unsound proof of {f}: {out}{err}");
        assert!(err.contains("in `bad`: cannot prove postcondition"), "{f}: {err}");
    }
}
