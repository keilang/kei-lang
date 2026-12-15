//! Roadmap X8: `kei review` sorts a change into what a human has to read and
//! what the machine has already checked.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn run(dir: &Path, prog: &str, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(prog).args(args).current_dir(dir).output().expect("run");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn git(dir: &Path, args: &[&str]) {
    let (code, _, err) = run(dir, "git", &[&["-c", "user.name=t", "-c", "user.email=t@example.com"], args].concat());
    assert_eq!(code, 0, "git {args:?}: {err}");
}

#[test]
fn review_separates_what_to_read_from_what_is_proved() {
    let kei = env!("CARGO_BIN_EXE_kei");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/review");
    let dir = std::env::temp_dir().join(format!("kei-review-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join("kei.mod"), "module example.com/t\n").unwrap();
    std::fs::copy(src.join("old/lib.kei"), dir.join("lib/lib.kei")).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "base"]);
    // the change is not committed: review looks at the working tree
    std::fs::copy(src.join("new/lib.kei"), dir.join("lib/lib.kei")).unwrap();

    let (code, out, err) = run(&dir, kei, &["review", "--base", "HEAD", "--json"]);
    assert_eq!(code, 0, "{err}");
    let r: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["packages"], serde_json::json!(["lib"]));
    let kinds = |key: &str| -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = r[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["kind"].as_str().unwrap().to_string(), i["name"].as_str().unwrap().to_string()))
            .collect();
        v.sort();
        v
    };
    let pairs = |xs: &[(&str, &str)]| -> Vec<(String, String)> { xs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    // a changed public spec, a new public function and a removed one need a
    // human; so do proved changes the contracts do not decide (ADR 0053): a
    // body under a contract that allows other results, a helper reached from
    // such a contract, and a body that prints ...
    assert_eq!(
        kinds("read"),
        pairs(&[
            ("added", "dec"),
            ("added", "fees"),
            ("behavior_open", "fee"),
            ("definition_changed", "pos"),
            ("helper_open", "part"),
            ("io_changed", "report"),
            ("removed", "gone")
        ])
    );
    let part = r["read"].as_array().unwrap().iter().find(|i| i["name"] == "part").unwrap();
    assert!(part["note"].as_str().unwrap().contains("`discount`"), "{part}");
    // the old and the new body ran on the same inputs (roadmap X9): the
    // example's call comes first and shows the new rate
    let fee = r["read"].as_array().unwrap().iter().find(|i| i["name"] == "fee").unwrap();
    assert_eq!(
        fee["outputs"]["first_difference"],
        serde_json::json!({"input": {"amount": 500}, "old": {"returned": 5}, "new": {"returned": 10}}),
        "{fee}"
    );
    assert!(fee["note"].as_str().unwrap().contains("first: `fee(amount = 500)`: `5` -> `10`"), "{fee}");
    // a helper's change also runs the function that reaches it
    assert_eq!(part["outputs"]["status"], "differ", "{part}");
    assert_eq!(part["outputs"]["reached"]["discount"]["status"], "differ", "{part}");
    // ... a proved implementation change under a contract that decides the
    // result, and proved helpers reached only from such contracts, do not
    assert_eq!(kinds("machine_checked"), pairs(&[("added", "h2"), ("body_changed", "twice"), ("contract_changed", "helper")]));
    let pos = r["read"].as_array().unwrap().iter().find(|i| i["name"] == "pos").unwrap();
    assert!(pos["note"].as_str().unwrap().contains("`inc`"), "{pos}");
    assert!(pos["diff"].as_array().unwrap().iter().any(|l| l == "+    = x >= 1"), "{pos}");

    let (code, md, err) = run(&dir, kei, &["review", "--base", "HEAD", "--markdown"]);
    assert_eq!(code, 0, "{err}");
    assert!(md.starts_with("## kei review\n\n**7 items need a human; 3 changes are machine-checked"), "{md}");
    assert!(md.contains("### Read these") && md.contains("### Machine-checked: no need to read"), "{md}");

    // nothing changed: nothing to read
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "change"]);
    let (code, _, err) = run(&dir, kei, &["review", "--base", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.starts_with("No Kei package changed against HEAD"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
