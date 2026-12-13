//! Roadmap X2: `kei verify` runs every counterexample before calling it a
//! bug. A counterexample that breaks the contract when run is `reproduced`;
//! one that does not (a proof missing a loop-invariant fact) is
//! `not_reproduced`. `--save-regressions` keeps the failing inputs, and
//! `kei test` runs them first.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn verify(path: &str) -> serde_json::Value {
    let (code, out, err) = kei(&["verify", path, "--json"]);
    assert_eq!(code, 1, "{err}");
    serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}{err}"))
}

fn replays(v: &serde_json::Value) -> Vec<(String, serde_json::Value)> {
    v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "K0301")
        .map(|d| (d["message"].as_str().unwrap().to_string(), d["replay"].clone()))
        .collect()
}

#[test]
fn every_bug_in_the_examples_is_confirmed_by_running_it() {
    let v = verify("examples/bugs.kei");
    let r = replays(&v);
    assert_eq!(r.len(), 5, "{v}");
    for (msg, rep) in &r {
        assert_eq!(rep["status"], "reproduced", "{msg}: {rep}");
        assert!(rep["note"].as_str().unwrap().contains("fails at line") || rep["note"].as_str().unwrap().contains("failing at line"));
    }
    // straight-line bugs are confirmed by their own counterexample, with the
    // check that fails at run time
    let by = |m: &str| r.iter().find(|(msg, _)| msg.contains(m)).map(|x| x.1.clone()).unwrap();
    assert_eq!(by("negation")["by"], "counterexample");
    assert_eq!(by("negation")["message"], "integer overflow");
    assert_eq!(by("division by zero")["message"], "division by zero");
    assert_eq!(by("MIN / -1")["by"], "counterexample");
    // the loop counterexample is a state inside the loop; testing finds the
    // input that reaches it
    let cd = by("loop invariant preserved");
    assert_eq!(cd["by"], "testing");
    assert_eq!(cd["input"]["n"], 1);
    // the inputs on entry are reported next to the counterexample
    let d = v["diagnostics"].as_array().unwrap().iter().find(|d| d["message"].as_str().unwrap().contains("countdown")).unwrap();
    assert_eq!(d["inputs"].as_array().unwrap().len(), 1, "{d}");
}

#[test]
fn a_counterexample_from_a_weak_invariant_is_not_called_a_bug() {
    let v = verify("tests/replay/spurious.kei");
    let r = replays(&v);
    assert_eq!(r.len(), 1, "{v}");
    assert_eq!(r[0].1["status"], "not_reproduced", "{v}");
    assert_eq!(r[0].1["counterexample_run"], true);
    let (_, _, err) = kei(&["verify", "tests/replay/spurious.kei"]);
    assert!(err.contains("not reproduced"), "{err}");
}

#[test]
fn arguments_the_harness_cannot_seed_are_still_tested() {
    let v = verify("tests/replay/arrays.kei");
    let r = replays(&v);
    assert_eq!(r[0].1["status"], "reproduced", "{v}");
    assert_eq!(r[0].1["by"], "testing");
    assert_eq!(r[0].1["counterexample_run"], false);
}

#[test]
fn no_replay_skips_running() {
    let (_, out, _) = kei(&["verify", "examples/bugs.kei", "--json", "--no-replay"]);
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert!(replays(&v).iter().all(|(_, r)| r.is_null()), "{v}");
}

#[test]
fn saved_regressions_run_first_in_kei_test() {
    let dir = std::env::temp_dir().join(format!("kei-replay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("bugs.kei");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/bugs.kei"), &file).unwrap();
    let f = file.to_str().unwrap();
    let (code, out, err) = kei(&["verify", f, "--json", "--save-regressions"]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    let saved = v["regressions_saved"].as_str().expect("saved");
    assert!(saved.ends_with("bugs.regressions.json"), "{saved}");
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(saved).unwrap()).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    assert!(cases.iter().any(|c| c["fn"] == "abs" && c["input"]["x"] == i64::MIN), "{doc}");
    // saving again does not duplicate cases
    kei(&["verify", f, "--json", "--save-regressions"]);
    let again: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(saved).unwrap()).unwrap();
    assert_eq!(again["cases"].as_array().unwrap().len(), cases.len());
    let (code, out, _) = kei(&["test", f, "--json"]);
    assert_eq!(code, 1);
    let t: serde_json::Value = serde_json::from_str(&out).unwrap();
    let abs = t["results"].as_array().unwrap().iter().find(|r| r["fn"] == "abs").unwrap();
    assert_eq!(abs["regressions"], 1, "{abs}");
    assert_eq!(abs["status"], "fail");
    assert_eq!(abs["seed_index"], 0, "the saved input fails first: {abs}");
    std::fs::remove_dir_all(&dir).ok();
}
