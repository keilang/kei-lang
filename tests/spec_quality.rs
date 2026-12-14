//! Roadmap V3: `kei verify --spec-check` finds contracts that prove less than
//! they appear to: contradictory `requires`, `ensures` that ask nothing of the
//! body, and body mutations that still verify. Every case in
//! `tests/spec_quality/` is written to be caught (or, `strong.kei`, not).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn check(file: &str) -> (i32, serde_json::Value) {
    let (code, out, err) = kei(&["verify", &format!("tests/spec_quality/{file}"), "--spec-check", "--json"]);
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}{err}"));
    (code, v)
}

fn func<'a>(v: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    v["functions"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("no {name} in {v}"))
}

fn codes(v: &serde_json::Value) -> Vec<String> {
    v["diagnostics"].as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap().to_string()).collect()
}

#[test]
fn contradictory_requires_are_an_error() {
    for (file, name) in [("vacuous.kei", "clamp"), ("vacuous_type.kei", "half")] {
        let (code, v) = check(file);
        assert_eq!(code, 1, "{v}");
        assert_eq!(v["ok"], false);
        assert_eq!(func(&v, name)["vacuous"], true, "{v}");
        // everything else about a vacuous function is noise
        assert_eq!(codes(&v), vec!["K0304"], "{v}");
    }
}

#[test]
fn ensures_implied_by_requires_and_types_are_flagged() {
    let (code, v) = check("trivial.kei");
    assert_eq!(code, 0, "warnings do not fail: {v}");
    assert_eq!(func(&v, "square")["trivial_ensures"], serde_json::json!([0]));
    assert_eq!(func(&v, "bump")["trivial_ensures"], serde_json::json!([0]));
    assert_eq!(func(&v, "bump")["vacuous"], false);
    assert!(codes(&v).iter().filter(|c| *c == "K0305").count() == 2, "{v}");
}

#[test]
fn surviving_mutants_point_at_weak_contracts() {
    let (code, v) = check("weak.kei");
    assert_eq!(code, 0, "{v}");
    let next = func(&v, "next");
    let survived: Vec<&str> =
        next["mutants"].as_array().unwrap().iter().filter(|m| m["result"] == "survived").map(|m| m["what"].as_str().unwrap()).collect();
    assert_eq!(survived, vec!["changing `1` to `2`"], "{next}");
    assert_eq!(next["spec_strength"], 0.5);
    let count = func(&v, "count_pos");
    let dropped =
        count["mutants"].as_array().unwrap().iter().any(|m| m["what"] == "dropping the assignment to `n`" && m["result"] == "survived");
    assert!(dropped, "{count}");
    assert!(count["spec_strength"].as_f64().unwrap() < 1.0);
    assert!(codes(&v).iter().all(|c| c == "K0306"), "{v}");
}

#[test]
fn ensures_that_no_result_can_meet_are_flagged() {
    // ADR 0055: proved only by never returning, which makes the code after
    // each call vacuous
    let (code, v) = check("never_returns.kei");
    assert_eq!(code, 0, "warnings do not fail: {v}");
    assert_eq!(func(&v, "wait_forever")["unsatisfiable"], true, "{v}");
    assert_eq!(codes(&v), vec!["K0308"], "{v}");
    // an ensures that some result meets is not flagged
    let (_, v) = check("strong.kei");
    assert_eq!(func(&v, "next")["unsatisfiable"], false, "{v}");
}

#[test]
fn exact_contracts_kill_every_mutant() {
    let (code, v) = check("strong.kei");
    assert_eq!(code, 0, "{v}");
    assert!(codes(&v).is_empty(), "{v}");
    for name in ["next", "sign"] {
        let f = func(&v, name);
        assert_eq!(f["spec_strength"], 1.0, "{f}");
        assert!(!f["mutants"].as_array().unwrap().is_empty());
    }
}

#[test]
fn cert_reports_spec_strength_on_request() {
    let (code, out, err) = kei(&["cert", "tests/spec_quality/weak.kei", "--spec-check"]);
    assert_eq!(code, 0, "{err}");
    let c: serde_json::Value = serde_json::from_str(&out).expect("json");
    let next = c["functions"].as_array().unwrap().iter().find(|f| f["name"] == "next").unwrap();
    assert_eq!(next["spec_strength"], 0.5, "{next}");
    assert_eq!(next["spec"]["mutants"].as_array().unwrap().len(), 2);
    // without the flag the certificate is unchanged (no mutation testing)
    let (_, out, _) = kei(&["cert", "tests/spec_quality/weak.kei"]);
    let c: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert!(c["functions"][0].get("spec_strength").is_none());
    // a vacuous contract makes the certificate fail
    let (code, out, _) = kei(&["cert", "tests/spec_quality/vacuous.kei", "--spec-check"]);
    assert_eq!(code, 1);
    let c: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert_eq!(c["ok"], false);
}
