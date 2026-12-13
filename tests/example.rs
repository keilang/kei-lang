//! Roadmap X7: `example` declarations. An example is a concrete case next to
//! the contracts: `kei verify` proves that the contracts of the functions it
//! calls decide its `assert`s, tells a contradiction from a contract that
//! does not decide, and `kei test` runs it (ADR 0038).

use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

const BANK_EXAMPLES: [&str; 5] = [
    "overdraft_is_refused",
    "the_whole_balance_can_be_withdrawn",
    "credit_leaves_other_accounts_alone",
    "transfer_moves_money",
    "a_refused_transfer_changes_nothing",
];

#[test]
fn the_bank_examples_follow_from_the_contracts_and_run() {
    let (code, out, err) = kei(&["verify", "examples/bank.kei", "--strict"]);
    let out = out + &err;
    assert_eq!(code, 0, "{out}");
    for e in BANK_EXAMPLES {
        assert!(out.contains(&format!("proved   example `{e}`")), "{e}: {out}");
    }
    let (code, _, err) = kei(&["test", "examples/bank.kei", "--strict", "-n", "50"]);
    assert_eq!(code, 0, "{err}");
    for e in BANK_EXAMPLES {
        assert!(err.contains(&format!("pass    example `{e}`")), "{e}: {err}");
    }
    // examples are not part of the program
    let (code, out, err) = kei(&["run", "examples/bank.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "25\n20\n[1, 9, 3]\n");
}

#[test]
fn the_bank_program_frees_every_buffer() {
    for mode in ["", "--no-verify"] {
        let mut args = vec!["run", "examples/bank.kei"];
        if !mode.is_empty() {
            args.push(mode);
        }
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(&args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("KEI_CC", "cc -DKEI_TRACK_ALLOC")
            .output()
            .expect("run kei");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{mode}: {err}");
        assert!(err.contains("kei-alloc: live=0"), "{mode}: leaked buffers: {err}");
    }
}

#[test]
fn the_certificate_counts_examples_per_function() {
    let (code, out, err) = kei(&["cert", "examples/bank.kei", "-n", "20"]);
    assert_eq!(code, 0, "{err}");
    let cert: Value = serde_json::from_str(&out).unwrap();
    let count =
        |name: &str| cert["functions"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap()["examples"].as_u64().unwrap();
    assert_eq!(count("withdraw"), 2);
    assert_eq!(count("transfer"), 2);
    assert_eq!(count("credit"), 1);
    assert_eq!(count("main"), 0);
    let kinds: Vec<&str> =
        cert["functions"].as_array().unwrap().iter().filter(|f| f["kind"] == "example").map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(kinds, BANK_EXAMPLES);
    // an example's body is its statement: the certificate carries its source
    // for `kei review`, from the header to the closing brace
    let ex = cert["functions"].as_array().unwrap().iter().find(|f| f["name"] == "overdraft_is_refused").unwrap();
    let text: Vec<&str> = ex["contract"]["text"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert_eq!(text.first(), Some(&"example overdraft_is_refused {"));
    assert!(text.contains(&"    assert !ok"), "{text:?}");
    assert_eq!(text.last(), Some(&"}"));
}

#[test]
fn a_contradicting_example_is_told_from_an_undecided_one() {
    let (code, out, err) = kei(&["verify", "tests/example/contradicts.kei"]);
    let out = out + &err;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("in `fee_of_500`: the example contradicts the contracts"), "{out}");
    assert!(out.contains("counterexample: f = 5"), "{out}");
    assert!(out.contains("running the example fails too"), "{out}");

    let (code, out, err) = kei(&["verify", "tests/example/undecided.kei"]);
    let out = out + &err;
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("in `fee_of_500`: the contracts do not decide this example's assertion"), "{out}");
    assert!(out.contains("running the example passes: the code agrees with the example"), "{out}");
    // an unproved example also keeps the program from being built
    let (code, _, err) = kei(&["build", "tests/example/undecided.kei", "-o", "/dev/null"]);
    assert_ne!(code, 0, "{err}");
}

#[test]
fn malformed_examples_are_reported() {
    let cases = [
        ("err1.kei", "K0230", "example `arithmetic` must call a function and `assert` its outcome"),
        ("err2.kei", "K0230", "example `no_assertion` must call a function and `assert` its outcome"),
        ("err3.kei", "K0202", "`four` cannot be called"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/example/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(&format!("error[{code}]")) && err.contains(msg), "{file}: {err}");
    }
    // the inputs of an example must satisfy the callee's `requires`
    let (code, out, err) = kei(&["verify", "tests/example/err4.kei"]);
    assert_eq!(code, 1);
    assert!((out + &err).contains("in `too_big`: cannot prove precondition of `double`"));
}
