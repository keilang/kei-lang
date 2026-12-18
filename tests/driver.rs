//! How `kei` reads its arguments (compiler/cli/driver.kei, roadmap R6e1):
//! the help, the version, flags it does not know or that lack a value,
//! numbers that are not a `u64`, the refusals of --strict and `dir/...`.
//! The outputs were the Rust driver's when the comparison with it was
//! frozen (roadmap R6e3, ADR 0072); tests/golden/driver.txt records them.

use std::path::Path;
use std::process::Command;

const CASES: &[&str] = &[
    "",
    "help",
    "-h",
    "--help",
    "version",
    "-V",
    "--version",
    "nonsense",
    "nonsense examples/verified.kei",
    "check --bogus",
    "check -x examples/verified.kei",
    "check --timeout",
    "check examples/verified.kei --seed",
    "check examples/verified.kei",
    "check --json examples/verified.kei",
    "check --strict --no-verify --allow-tested examples/verified.kei",
    "check --strict --timeout 10001 --depth 3 --json examples/verified.kei",
    "check --strict --timeout +0010000 --steps 20 examples/verified.kei",
    "check --strict --timeout 99999999999999999999 examples/verified.kei",
    "check --strict --max-states 0 examples/verified.kei",
    "check --strict --sequences 9999 examples/verified.kei",
    "check --strict --depth 0 examples/verified.kei",
    "check --strict --depth 5000 --steps abc examples/verified.kei",
    "check --strict --stability -1 --seed 18446744073709551616 examples/verified.kei",
    "check examples/...",
    "check --json tests/fix/...",
    "check nowhere/...",
    "build examples/...",
    "fix ...",
    "explain",
];

fn output(args: &str) -> (i32, String, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(env!("CARGO_BIN_EXE_kei"))
        .args(args.split_whitespace())
        .env_remove("KEI_STRICT")
        .current_dir(root)
        .output()
        .expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The record of one case; the usage text, which many cases print, is
/// recorded once at the top.
fn run(args: &str, usage: &str) -> String {
    let (code, out, err) = output(args);
    let short = |s: String| s.replace(usage, "(the usage above)\n");
    format!("$ kei {args}\nexit {code}\n--- stdout\n{}--- stderr\n{}", short(out), short(err))
}

#[test]
fn arguments_are_read_as_recorded() {
    let usage = output("help").1;
    assert!(usage.len() > 500, "{usage}");
    let want: String = format!("--- usage\n{usage}\n") + &CASES.iter().map(|c| run(c, &usage) + "\n").collect::<String>();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/driver.txt");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    for (w, g) in want.split("\n$ kei ").zip(got.split("\n$ kei ")) {
        assert_eq!(g, w, "tests/golden/driver.txt (rewrite with `KEI_REGEN=1 cargo test --test driver` if the change is intended)");
    }
    assert_eq!(got, want);
}

#[test]
fn the_version_is_the_crate_version() {
    let out = output("version").1;
    assert_eq!(out.trim(), format!("kei {}", env!("CARGO_PKG_VERSION")), "compiler/cli/driver.kei kei_version");
}
