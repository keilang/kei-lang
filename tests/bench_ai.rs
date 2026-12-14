//! Roadmap X4: the AI benchmark in bench/ai. Every reference solution must
//! pass its own scorer (proved and tested under --strict, contracts intact),
//! and the scorer must reject answers that change a contract or a given
//! definition, also when only `kei spec-lock` checks the contracts (ADR 0041,
//! ADR 0042).

use std::path::Path;
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn score(args: &[&str]) -> (bool, String) {
    let out = Command::new("python3")
        .arg("bench/ai/score.py")
        .args(args)
        .env("KEI", env!("CARGO_BIN_EXE_kei"))
        .current_dir(root())
        .output()
        .expect("run python3 bench/ai/score.py");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn every_reference_passes_also_when_its_contracts_are_frozen() {
    let (_, list) = score(&["list"]);
    assert_eq!(list.lines().count(), 50, "{list}");
    // one after the other: both prove all fifty tasks
    for mode in [None, Some("--frozen")] {
        let (ok, out) = score(&["selftest"].into_iter().chain(mode).collect::<Vec<_>>());
        assert!(ok && out.contains("50/50 references pass"), "{mode:?}: {out}");
    }
}

#[test]
fn prompts_hide_bodies_and_proofs() {
    let (ok, out) = score(&["prompt", "19-parse-nat"]);
    assert!(ok, "{out}");
    let p = &out[out.find("```kei").expect("a kei block")..];
    assert!(p.contains("pub fn parse_nat(s: Str) -> Option<Int>"), "{p}");
    assert!(p.contains("spec fn value"), "{p}");
    assert!(p.contains("// write the body"), "{p}");
    assert!(!p.contains("lemma fn"), "{p}");
    assert!(!p.contains("invariant"), "{p}");
}

#[test]
fn answers_that_change_the_task_fail() {
    let dir = std::env::temp_dir().join(format!("kei-bench-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = std::fs::read_to_string(root().join("bench/ai/tasks/02-count.kei")).unwrap();
    let cases = [
        ("weaker", src.replace("ensures result == count_to(xs, v, len(xs))", "ensures result >= 0 || true"), "contract of count changed"),
        ("spec", src.replace("count_to(xs, v, n - 1) + (if", "count_to(xs, v, n - 1) * 1 + (if"), "given definition count_to changed"),
        ("private", src.replace("pub fn count", "fn count"), "missing pub fn count"),
        ("wrong", src.replace("c = c + 1", "c = c + 2"), "kei cert --strict is not ok"),
    ];
    for (name, text, why) in cases {
        let f = dir.join(format!("{name}.kei"));
        std::fs::write(&f, text).unwrap();
        let (ok, out) = score(&["score", "02-count", f.to_str().unwrap()]);
        assert!(!ok && out.contains(why), "{name}: {out}");
        // frozen mode (roadmap X5): `kei spec-lock` alone refuses the same
        // answers, without the scorer's own contract checks
        let (ok, out) = score(&["score", "02-count", f.to_str().unwrap(), "--frozen"]);
        let want = if name == "wrong" { "kei cert --strict is not ok" } else { "K0604" };
        assert!(!ok && out.contains(want), "{name} (frozen): {out}");
    }
    let rec = src
        .replace("    ensures result == count_to(xs, v, len(xs))\n", "    ensures result == count_to(xs, v, len(xs))\n    decreases 0\n");
    let f = dir.join("decreases.kei");
    std::fs::write(&f, rec).unwrap();
    let (ok, out) = score(&["score", "02-count", f.to_str().unwrap()]);
    assert!(ok, "an added decreases clause is allowed: {out}");
    let (ok, out) = score(&["score", "02-count", f.to_str().unwrap(), "--frozen"]);
    assert!(ok, "an added decreases clause is allowed when frozen: {out}");
    let _ = std::fs::remove_dir_all(&dir);
}
