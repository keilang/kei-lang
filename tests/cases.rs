//! Runs the declarative test cases of tests/cases/*.json with the Kei test
//! runner (compiler/testrun, roadmap R6e4, ADR 0072). The Rust tests move
//! there one file at a time; tests/cases/README.md lists where each went.

use std::path::Path;
use std::process::Command;

#[test]
fn declarative_cases_pass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let kei = env!("CARGO_BIN_EXE_kei");
    let bin = root.join("target").join(format!("testrun-{}", std::process::id()));
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let o = Command::new(kei).args(["build", "compiler/testrun", "-o"]).arg(&bin).current_dir(root).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8).to_string();
    let o = Command::new(&bin).args(["--kei", kei, "--jobs", &jobs]).current_dir(root).output().unwrap();
    let _ = std::fs::remove_file(&bin);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{out}{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.contains(" cases, 0 failed"), "{out}");
}
