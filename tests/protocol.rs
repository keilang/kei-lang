//! Roadmap V7: `protocol` declarations and `kei check-protocol` (ADR 0039).
//! Two-phase commit holds in every reachable state, versions with a bug
//! come back with the shortest trace, an action that is never taken fails,
//! and a guard that no invariant needs is a warning.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn check(path: &str, extra: &[&str]) -> (i32, Value) {
    let mut args = vec!["check-protocol", path, "--json"];
    args.extend(extra);
    let (code, out, err) = kei(&args);
    (code, serde_json::from_str(&out).unwrap_or_else(|_| panic!("not JSON: {out}{err}")))
}

fn codes(v: &Value) -> Vec<String> {
    v["diagnostics"].as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap().to_string()).collect()
}

/// The actions of a violation's trace, as `name(args)`.
fn trace(v: &Value) -> Vec<String> {
    let d = &v["diagnostics"][0]["message"];
    let m = d.as_str().unwrap();
    m.lines().skip(1).map(|l| l.split_whitespace().nth(1).unwrap_or("").to_string()).collect()
}

#[test]
fn two_phase_commit_holds_in_every_reachable_state() {
    let (code, v) = check("examples/twophase.kei", &[]);
    assert_eq!(code, 0, "{v}");
    let p = &v["protocols"][0];
    assert_eq!(p["name"], "TwoPhase");
    assert_eq!(p["status"], "explored");
    // the TLA+ model TwoPhase with three resource managers has 288 states
    assert_eq!(p["states"], 288, "{p}");
    // every action is taken
    for (a, n) in p["actions"].as_object().unwrap() {
        assert!(n.as_u64().unwrap() > 0, "{a} never taken");
    }
    // removing the guards of six actions breaks an invariant; the guard of
    // rm_prepare protects a property of histories (an RM that aborted never
    // prepares), which no state invariant states
    assert_eq!(p["mutants"], 7);
    assert_eq!(p["mutants_caught"], 6);
    assert_eq!(codes(&v), ["K0234"]);
    assert!(v["diagnostics"][0]["message"].as_str().unwrap().contains("`rm_prepare`"));
    // one more action reaches every state: the exploration is complete
    let (_, v) = check("examples/twophase.kei", &["--depth", "11"]);
    assert_eq!(v["protocols"][0]["complete"], true, "{v}");
    // the actions are ordinary functions: proved under their guards and the invariants
    let (code, _, err) = kei(&["verify", "examples/twophase.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("proved   function `TwoPhase@rm_prepare`"), "{err}");
}

#[test]
fn each_broken_invariant_comes_back_with_the_shortest_trace() {
    let (code, v) = check("tests/protocol/bug_commit.kei", &[]);
    assert_eq!(code, 1);
    assert_eq!(codes(&v), ["K0232"]);
    let m = v["diagnostics"][0]["message"].as_str().unwrap();
    assert!(m.contains("invariant `consistent` is violated after 5 action(s)"), "{m}");
    assert_eq!(
        trace(&v),
        ["init", "rm_prepare(r:", "tm_rcv_prepared(r:", "tm_commit()", "rm_choose_to_abort(r:", "rm_rcv_commit(r:"],
        "{m}"
    );
    assert_eq!(v["protocols"][0]["status"], "violated");

    let (code, v) = check("tests/protocol/bug_prepared_first.kei", &[]);
    assert_eq!(code, 1);
    let m = v["diagnostics"][0]["message"].as_str().unwrap();
    assert!(m.contains("invariant `prepared_first` is violated after 1 action(s)"), "{m}");

    let (code, v) = check("tests/protocol/bug_sizes.kei", &[]);
    assert_eq!(code, 1);
    let m = v["diagnostics"][0]["message"].as_str().unwrap();
    assert!(m.contains("invariant `sizes` is violated after 2 action(s)"), "{m}");
    assert!(m.contains("rm = [Aborted, Aborted]"), "{m}");
}

#[test]
fn a_failing_action_and_an_action_never_taken_are_errors() {
    let (code, v) = check("tests/protocol/action_fails.kei", &[]);
    assert_eq!(code, 1);
    let m = v["diagnostics"][0]["message"].as_str().unwrap();
    assert!(m.contains("action `rm_reset` fails after 2 earlier action(s): array index out of bounds"), "{m}");
    assert!(m.contains("rm_reset(r: 3)"), "{m}");

    let (code, v) = check("tests/protocol/untaken.kei", &[]);
    assert_eq!(code, 1);
    assert!(codes(&v).contains(&"K0233".to_string()), "{v}");
    assert_eq!(v["protocols"][0]["status"], "vacuous");
    assert_eq!(v["protocols"][0]["actions"]["tm_forget"], 0);
}

#[test]
fn malformed_protocols_are_rejected() {
    let (code, out, err) = kei(&["check", "tests/protocol/bad_params.kei", "--json"]);
    assert_eq!(code, 1, "{out}{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let msgs: Vec<&str> = v["diagnostics"].as_array().unwrap().iter().map(|d| d["message"].as_str().unwrap()).collect();
    assert_eq!(codes(&v), ["K0231", "K0231", "K0231"], "{msgs:?}");
    assert!(msgs[0].contains("parameter `n` of action `send_int` has type `Int`"), "{msgs:?}");
    assert!(msgs[1].contains("parameter `m` of action `send`"), "{msgs:?}");
    assert!(msgs[2].contains("protocol `Idle` has no action"), "{msgs:?}");
}

#[test]
fn test_and_cert_explore_protocols_too() {
    let (code, _, err) = kei(&["test", "examples/twophase.kei"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("ok      protocol `TwoPhase`: invariants hold in 288 states within 10 actions"), "{err}");
    assert!(!err.contains("TwoPhase@init"), "the initial state is the explorer's to check: {err}");
    let (code, _, err) = kei(&["test", "tests/protocol/bug_commit.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("K0232"), "{err}");

    let (code, out, err) = kei(&["cert", "examples/twophase.kei"]);
    assert_eq!(code, 0, "{err}");
    let c: Value = serde_json::from_str(&out).unwrap();
    let p = &c["protocols"][0];
    assert_eq!(p["states"], 288);
    assert_eq!(p["depth"], 10);
    assert_eq!(p["mutants_caught"], 6);
}
