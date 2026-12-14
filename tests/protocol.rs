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
    // the invariants are inductive, so they hold whatever the depth (ADR 0054)
    assert_eq!(p["assurance"], "proved", "{p}");
    assert!(p["inductive"].as_object().unwrap().values().all(|x| x == true), "{p}");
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
    assert!(err.contains("ok      protocol `TwoPhase`: invariants proved for every reachable state (by induction); explored 288 states within 10 actions"), "{err}");
    assert!(!err.contains("TwoPhase@init"), "the initial state is the explorer's to check: {err}");
    assert!(err.contains("ok      actor `Cluster` implements `TwoPhase`: 10000 random sequences"), "{err}");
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
    assert_eq!(p["assurance"], "proved");
    let a = &c["actors"][0];
    assert_eq!(a["implements"], "TwoPhase");
    assert_eq!(a["status"], "tested");
    assert_eq!(a["seed"], 42);
}

#[test]
fn an_actor_refines_its_protocol() {
    // proved: every action of the actor does to its view what the
    // protocol's action does to the protocol's state
    let (code, _, err) = kei(&["verify", "examples/twophase.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("proved   function `Cluster@rm_prepare`"), "{err}");
    assert!(err.contains("proved   function `Cluster@init`"), "{err}");
    // tested: ten thousand random sequences agree with the protocol
    let (code, v) = check("examples/twophase.kei", &[]);
    assert_eq!(code, 0, "{v}");
    let a = &v["actors"][0];
    assert_eq!(a["name"], "Cluster");
    assert_eq!(a["implements"], "TwoPhase");
    assert_eq!(a["status"], "tested");
    assert_eq!(a["sequences"], 10000);
    for (name, n) in a["actions"].as_object().unwrap() {
        assert!(n.as_u64().unwrap() > 0, "{name} never run");
    }
}

#[test]
fn an_actor_that_parts_from_its_protocol_is_caught_twice() {
    // the proof fails at the action, with the state variable that differs
    let (code, _, err) = kei(&["verify", "tests/protocol/actor_bug.kei"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("in `Cluster@rm_prepare`: cannot prove the view's `prepared_msg` is what `TwoPhase.rm_prepare` makes it"),
        "{err}"
    );
    // stateful testing finds the shortest sequence and the variable that differs
    let (code, v) = check("tests/protocol/actor_bug.kei", &[]);
    assert_eq!(code, 1);
    assert_eq!(v["actors"][0]["status"], "failed");
    assert!(codes(&v).contains(&"K0236".to_string()), "{v}");
    let d = v["diagnostics"].as_array().unwrap().iter().find(|d| d["code"] == "K0236").unwrap();
    let m = d["message"].as_str().unwrap();
    assert!(m.contains("after 1 action(s), ending with `rm_prepare`"), "{m}");
    assert!(m.contains("`prepared_msg`: the protocol has"), "{m}");
}

#[test]
fn an_actor_must_match_its_protocol() {
    let (code, out, err) = kei(&["check", "tests/protocol/bad_actor.kei", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let ds = v["diagnostics"].as_array().unwrap();
    // reported alone: the generated functions are not checked until the actor fits
    assert!(ds.iter().all(|d| d["code"] == "K0235"), "{v}");
    let ms: Vec<&str> = ds.iter().map(|d| d["message"].as_str().unwrap()).collect();
    assert!(ms.iter().any(|m| m.contains("takes (who: Int), but the protocol's action takes ()")), "{ms:?}");
    assert!(ms.iter().any(|m| m.contains("`steal` of actor `Mutex` is not an action of protocol `Lock`")), "{ms:?}");
    assert!(ms.iter().any(|m| m.contains("takes (k: Small), but the protocol's action takes (k: Int)")), "{ms:?}");
    assert!(ms.iter().any(|m| m.contains("actor `Idle` has no action")), "{ms:?}");
}

#[test]
fn an_actor_implements_the_protocol_of_its_own_package() {
    // lib has a protocol of the same name whose action adds 2 * k
    let (code, _, err) = kei(&["verify", "tests/protocol/shadow"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("proved   function `Tally@add`"), "{err}");
    let (code, v) = check("tests/protocol/shadow", &[]);
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["actors"][0]["status"], "tested", "{v}");
}

#[test]
fn a_cached_proof_is_redone_when_the_protocol_action_changes() {
    let dir = std::env::temp_dir().join(format!("kei-actor-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("c.kei");
    let src = "protocol Counter {\n    var n: Int = 0\n\n    action add(k in 0..3)\n        requires n < 100\n    {\n        n = n + k\n    }\n\n    invariant small: 0 <= n && n < 103\n}\n\nactor C implements Counter {\n    var m: Int = 0\n\n    refines {\n        n: m,\n    }\n\n    action add(k: Int) {\n        m = m + k\n    }\n}\n\nfn main() {\n}\n";
    std::fs::write(&file, src).unwrap();
    let path = file.to_str().unwrap();
    let (code, _, err) = kei(&["verify", path]);
    assert_eq!(code, 0, "{err}");
    // only the protocol's body changes: the actor's proof must not come from the cache
    std::fs::write(&file, src.replace("n = n + k", "n = n + 2 * k")).unwrap();
    let (code, _, err) = kei(&["verify", path]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("the view's `n` is what `Counter.add` makes it"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invariants_not_proved_by_induction_are_reported() {
    // ADR 0054: `exclusive` holds in all 8 reachable states, but `acquire`
    // breaks it from an unreachable one, so the proof by induction fails
    let (code, v) = check("tests/protocol/not_inductive.kei", &[]);
    assert_eq!(code, 0, "{v}");
    let p = &v["protocols"][0];
    assert_eq!(p["assurance"], "complete", "{p}");
    assert_eq!(p["inductive"]["acquire"], false, "{p}");
    assert_eq!(p["inductive"]["release"], true, "{p}");
    assert!(codes(&v).contains(&"K0240".to_string()), "{v}");
    let k = v["diagnostics"].as_array().unwrap().iter().find(|d| d["code"] == "K0240").unwrap();
    assert!(k["hint"].as_str().unwrap().contains("`acquire`"), "{k}");
    // fewer actions than the default do not reach every state: bounded
    let (_, v) = check("tests/protocol/not_inductive.kei", &["--depth", "2"]);
    assert_eq!(v["protocols"][0]["assurance"], "bounded", "{v}");
    // exploring less than the defaults is an escape: refused under --strict,
    // recorded in the certificate
    let (code, _, err) = kei(&["check-protocol", "tests/protocol/not_inductive.kei", "--depth", "3", "--strict"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("K0601") && err.contains("--depth"), "{err}");
    let (_, out, _) = kei(&["cert", "tests/protocol/not_inductive.kei", "--depth", "3"]);
    let c: Value = serde_json::from_str(&out).unwrap();
    assert!(c["escapes"].as_array().unwrap().iter().any(|e| e["kind"] == "protocol_bounds_lowered"), "{c}");
    // and a protocol whose invariants were proved and no longer are is a
    // lowered assurance for `kei cert --diff`
    let dir = std::env::temp_dir().join(format!("kei-induction-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (_, old, _) = kei(&["cert", "examples/twophase.kei"]);
    let mut lowered: Value = serde_json::from_str(&old).unwrap();
    lowered["protocols"][0]["assurance"] = "bounded".into();
    std::fs::write(dir.join("old.json"), &old).unwrap();
    std::fs::write(dir.join("new.json"), lowered.to_string()).unwrap();
    let (code, out, err) =
        kei(&["cert", "--diff", dir.join("old.json").to_str().unwrap(), dir.join("new.json").to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("protocol_assurance_lowered"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
