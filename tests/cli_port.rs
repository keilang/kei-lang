//! Roadmap R6d (ADR 0071): the commands of `kei` move from the Rust driver
//! into keifront (compiler/cli). Until the Rust ones are deleted, each
//! command that has moved must print exactly what the Rust one prints:
//! standard output, standard error and exit status, as text and as JSON.
//! KEI_RUST_CLI=1 runs the Rust command.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Exit status, standard output and standard error of `kei ARGS` in `dir`.
fn run(dir: &Path, args: &[&str], rust: bool) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kei"));
    cmd.args(args).current_dir(dir);
    if rust {
        cmd.env("KEI_RUST_CLI", "1");
    } else {
        cmd.env_remove("KEI_RUST_CLI");
    }
    let out = cmd.output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The arguments for which the two commands differ, run on a few threads.
fn differences(dir: &Path, cases: Vec<Vec<String>>) -> Vec<String> {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    let chunks: Vec<Vec<Vec<String>>> = (0..n).map(|i| cases.iter().skip(i).step_by(n).cloned().collect()).collect();
    std::thread::scope(|s| {
        let hs: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(move || {
                    let mut out = vec![];
                    for args in chunk {
                        let a: Vec<&str> = args.iter().map(String::as_str).collect();
                        let r = run(dir, &a, true);
                        let k = run(dir, &a, false);
                        if r != k {
                            out.push(format!("kei {}:\n  rust: {r:?}\n  kei:  {k:?}", args.join(" ")));
                        }
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

fn files(dir: &str, ext: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root().join(dir))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == ext))
        .map(|p| p.strip_prefix(root()).unwrap().display().to_string())
        .collect();
    out.sort();
    out
}

fn dirs(dir: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root().join(dir))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n != "seed"))
        .map(|p| p.strip_prefix(root()).unwrap().display().to_string())
        .collect();
    out.sort();
    out
}

/// `kei check`, text and JSON, on programs that pass and programs that
/// fail in every way the front end reports (with excerpts and repairs).
#[test]
fn check_prints_what_the_rust_command_printed() {
    let broken = std::env::temp_dir().join(format!("kei-cli-port-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&broken);
    std::fs::create_dir_all(&broken).unwrap();
    for f in files("tests/fix", "broken") {
        let name = Path::new(&f).file_stem().unwrap().to_string_lossy().to_string();
        std::fs::copy(root().join(&f), broken.join(format!("{name}.kei"))).unwrap();
    }
    let mut paths: Vec<String> = vec![];
    paths.extend(files("tests/ui", "kei"));
    paths.extend(files("tests/check", "kei"));
    paths.extend(files("examples", "kei"));
    paths.extend(dirs("examples"));
    paths.extend(dirs("std"));
    paths.extend(dirs("tests"));
    let mut fixes: Vec<String> = std::fs::read_dir(&broken).unwrap().flatten().map(|e| e.path().display().to_string()).collect();
    fixes.sort();
    paths.extend(fixes);
    paths.push("no/such/file.kei".into());
    let mut cases = vec![];
    for p in &paths {
        cases.push(vec!["check".to_string(), p.clone()]);
        cases.push(vec!["check".to_string(), p.clone(), "--json".to_string()]);
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    let _ = std::fs::remove_dir_all(&broken);
    assert!(n > 200, "only {n} cases");
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei verify` (roadmap R6d4, R6d6): packages that prove cleanly, programs
/// with counterexamples to replay, one with an obligation for Lean, one
/// that does not load and one that does not exist, as text and as JSON,
/// and with the flags that change the report.
#[test]
fn verify_reports_what_the_rust_command_reported() {
    let mut cases = vec![];
    for p in [
        "std/strmap",
        "examples/wc",
        "examples/verified.kei",
        "tests/counterexample/values.kei",
        "tests/replay/arrays.kei",
        "tests/example/contradicts.kei",
        "tests/lean/cube.kei",
        "tests/check/fns.kei",
        "no/such/file.kei",
    ] {
        for flags in [&[][..], &["--json"], &["--strict"], &["--no-replay", "--json"]] {
            let mut a = vec!["verify".to_string()];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.to_string());
            cases.push(a);
        }
    }
    cases.push(vec!["verify".into(), "examples/wc/...".into()]);
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei verify` on a function whose loop lost its invariants (roadmap
/// R6d6): the same candidate invariants, proofs and fix.
#[test]
fn verify_suggests_what_the_rust_command_suggested() {
    let src = std::fs::read_to_string(root().join("examples/search.kei")).unwrap();
    let start = src.find("fn binary_search(").unwrap();
    let end = start + src[start..].find("\nfn ").unwrap();
    let body: String = src[start..end].lines().filter(|l| !l.trim_start().starts_with("invariant ")).map(|l| format!("{l}\n")).collect();
    let stripped = format!("{}{}{}", &src[..start], body, &src[end + 1..]);
    let tmp = std::env::temp_dir().join(format!("kei-cli-port-infer-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("search.kei"), stripped).unwrap();
    let mut cases = vec![];
    for flags in [&[][..], &["--json"], &["--no-replay"]] {
        let mut a = vec!["verify".to_string()];
        a.extend(flags.iter().map(|f| f.to_string()));
        a.push("search.kei".to_string());
        cases.push(a);
    }
    let n = cases.len();
    let d = differences(&tmp, cases);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei test` and `kei check-protocol` on programs with protocols and
/// actors (roadmap R6d7): violations, actions never taken, guard mutants,
/// induction proofs and actors that part from their protocol.
#[test]
fn protocols_report_what_the_rust_command_reported() {
    let mut cases = vec![];
    let mut paths: Vec<String> = files("tests/protocol", "kei");
    paths.push("tests/protocol/shadow".into());
    paths.push("examples/twophase.kei".into());
    for p in &paths {
        for args in [
            &["test", "-n", "50"][..],
            &["test", "--json", "-n", "50"],
            &["check-protocol"],
            &["check-protocol", "--json"],
            &["check-protocol", "--depth", "3", "--seed", "7", "--steps", "5", "--sequences", "50"],
        ] {
            let mut a: Vec<String> = args.iter().map(|x| x.to_string()).collect();
            a.push(p.clone());
            cases.push(a);
        }
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei test --simulate` (roadmap R6d10): the same report for a passing
/// and a failing simulation, as text and as JSON. (With several runs and a
/// failure, the Rust command's `max_steps` also counts runs after the
/// failing one that happened to finish, so only a single failing run is
/// compared as JSON.)
#[test]
fn simulate_reports_what_the_rust_command_reported() {
    let mut cases = vec![];
    let mut paths: Vec<String> = dirs("tests/sim").into_iter().map(|d| format!("{d}/main.kei")).collect();
    paths.push("examples/hello.kei".into());
    paths.push("tests/protocol/bad_params.kei".into());
    for p in &paths {
        for flags in [&["-n", "1"][..], &["-n", "20"], &["--json", "-n", "1"], &["-n", "5", "--seed", "9"]] {
            let mut a = vec!["test".to_string(), "--simulate".to_string()];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.clone());
            cases.push(a);
        }
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// A command, after an edit of a file (FILE, FROM, TO) when there is one.
type Step<'a> = (&'a [&'a str], Option<(&'a str, &'a str, &'a str)>);

/// `kei fix` and `kei spec-lock` (roadmap R6d9): the same report, the
/// same exit status, and the same files written, each command working on
/// its own copy.
#[test]
fn fix_and_spec_lock_write_what_the_rust_commands_wrote() {
    let tmp = std::env::temp_dir().join(format!("kei-cli-port-fix-{}", std::process::id()));
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Gone(tmp);
    // what the command did in a fresh copy of `files`: its output, and
    // the files afterwards
    let outcome = |rust: bool, files: &[(&str, String)], steps: &[Step]| {
        let d = dir.0.join(if rust { "rust" } else { "kei" });
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (name, text) in files {
            std::fs::write(d.join(name), text).unwrap();
        }
        let mut log = vec![];
        for (args, edit) in steps {
            if let Some((file, from, to)) = edit {
                let p = d.join(file);
                let t = std::fs::read_to_string(&p).unwrap().replacen(from, to, 1);
                std::fs::write(&p, t).unwrap();
            }
            log.push(format!("{:?}", run(&d, args, rust)));
        }
        let mut names: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names {
            log.push(format!("{}: {}", p.file_name().unwrap().to_string_lossy(), std::fs::read_to_string(&p).unwrap_or_default()));
        }
        log
    };
    let mut differ = vec![];
    for b in files("tests/fix", "broken") {
        let text = std::fs::read_to_string(root().join(&b)).unwrap();
        for flags in [&[][..], &["--json"], &["--dry-run"], &["--dry-run", "--json"]] {
            let mut args = vec!["fix"];
            args.extend(flags);
            args.push("x.kei");
            let steps: &[Step] = &[(&args, None)];
            let files = [("x.kei", text.clone())];
            if outcome(true, &files, steps) != outcome(false, &files, steps) {
                differ.push(format!("kei {} on {b}", args.join(" ")));
            }
        }
    }
    let p = "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result > x\n{\n    return x + 1\n}\n\npub struct P {\n    a: Int,\n}\n";
    let files = [("p.kei", p.to_string()), ("bad.kei", "fn broken( -> Int {\n".to_string())];
    let steps: &[Step] = &[
        (&["spec-lock", "p.kei"], None),
        (&["spec-lock", "--json", "bad.kei"], None),
        (&["check", "p.kei"], Some(("p.kei", "x < 100", "x < 50"))),
        (&["fix", "p.kei"], None),
        (&["spec-lock", "p.kei"], None),
        (&["spec-lock", "--json", "p.kei"], Some(("p.kei", "x < 50", "x < 10"))),
        (&["spec-lock", "."], None),
    ];
    if outcome(true, &files, steps) != outcome(false, &files, steps) {
        differ.push(format!("spec-lock: rust {:?}\nkei {:?}", outcome(true, &files, steps), outcome(false, &files, steps)));
    }
    assert!(differ.is_empty(), "{} differ:\n{}", differ.len(), differ.join("\n"));
}

/// `kei build` and `kei run` (roadmap R6d8): the same diagnostics, the
/// same refusal or acceptance of unproven functions, the same program, and
/// with `kei run` the same output and exit status.
#[test]
fn build_does_what_the_rust_command_did() {
    let tmp = std::env::temp_dir().join(format!("kei-cli-port-build-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Gone(tmp);
    let mut cases = vec![];
    let paths = [
        "examples/hello.kei",
        "examples/bugs.kei",
        "examples/tested.kei",
        "examples/wc",
        "std/strmap",
        "tests/protocol/bad_params.kei",
        "no/such/file.kei",
    ];
    for (i, p) in paths.iter().enumerate() {
        for (j, flags) in [&[][..], &["--json"], &["--no-verify"], &["--allow-tested"], &["--allow-tested", "--json"]].iter().enumerate() {
            let out = dir.0.join(format!("p{i}-{j}")).display().to_string();
            let mut a = vec!["build".to_string(), "-o".to_string(), out];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.to_string());
            cases.push(a);
        }
    }
    for p in ["examples/hello.kei", "examples/verified.kei", "examples/bugs.kei", "examples/wc"] {
        for flags in [&[][..], &["--json"], &["--no-verify"]] {
            let mut a = vec!["run".to_string()];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.to_string());
            cases.push(a);
        }
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei test` (roadmap R6d5): the same results and report, as text and as
/// JSON, with saved regression inputs run first.
#[test]
fn test_reports_what_the_rust_command_reported() {
    let mut cases = vec![];
    for p in [
        "std/strmap",
        "examples/wc",
        "examples/verified.kei",
        "tests/counterexample/values.kei",
        "tests/ui/user_extern.kei",
        "no/such/file.kei",
    ] {
        for flags in [&[][..], &["--json"], &["-n", "50", "--seed", "7"]] {
            let mut a = vec!["test".to_string()];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.to_string());
            cases.push(a);
        }
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
    // saved inputs: Int, Bool and F64 (as numbers and as strings), and
    // cases for a function that is gone or whose input does not fit
    let tmp = std::env::temp_dir().join(format!("kei-cli-port-test-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Gone(tmp);
    std::fs::write(
        dir.0.as_path().join("saved.kei"),
        "fn half(x: Int, b: Bool, f: F64) -> Int\n    requires 0 <= x && x <= 1000\n    ensures result <= x\n{\n    if b {\n        return x / 2\n    }\n    return x\n}\n\nfn bad(x: Int) -> Int\n    ensures result != 123457\n{\n    return x\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.0.as_path().join("saved.regressions.json"),
        r#"{"kei_regressions": 1, "cases": [
            {"fn": "half", "input": {"x": 7, "b": true, "f": 1.5}},
            {"fn": "half", "input": {"x": "9", "b": "false", "f": "-2.5e3"}},
            {"fn": "half", "input": {"x": 1}},
            {"fn": "gone", "input": {"x": 1}},
            {"fn": "bad", "input": {"x": 123457}}
        ]}"#,
    )
    .unwrap();
    let cases: Vec<Vec<String>> =
        [&["test", "saved.kei"][..], &["test", "--json", "saved.kei"]].iter().map(|a| a.iter().map(|s| s.to_string()).collect()).collect();
    let d = differences(dir.0.as_path(), cases);
    assert!(d.is_empty(), "{}", d.join("\n"));
    // parameters named like C keywords, and a seed of 2^63 or more, reach
    // the harness intact
    std::fs::write(
        dir.0.join("words.kei"),
        "fn pick(default: Int, int: Bool, register: Int) -> Int\n    ensures int ==> result == default\n{\n    if int {\n        return default\n    }\n    return register\n}\n",
    )
    .unwrap();
    let cases: Vec<Vec<String>> = [&["test", "words.kei"][..], &["test", "--json", "--seed", "18446744073709551615", "words.kei"]]
        .iter()
        .map(|a| a.iter().map(|s| s.to_string()).collect())
        .collect();
    let d = differences(dir.0.as_path(), cases);
    assert!(d.is_empty(), "{}", d.join("\n"));
    let (code, _, err) = run(dir.0.as_path(), &["test", "words.kei"], false);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = run(dir.0.as_path(), &["test", "--json", "saved.kei"], false);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("\"regressions\": 2") && out.contains("\"regressions\": 1"), "{out}");
}

/// `kei explain` for every code (and unknown ones).
#[test]
fn explain_prints_what_the_rust_command_printed() {
    let mut cases: Vec<Vec<String>> = (0..1000).map(|i| vec!["explain".to_string(), format!("K{i:04}")]).collect();
    cases.push(vec!["explain".into(), "k0101".into()]);
    cases.push(vec!["explain".into(), "".into()]);
    cases.push(vec!["explain".into()]);
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{}", d.join("\n"));
    // the codes exist: not every case is "unknown code"
    let (code, out, _) = run(&root(), &["explain", "K0604"], false);
    assert_eq!(code, 0);
    assert!(out.starts_with("K0604: "), "{out}");
}

/// keifront is `kei` (roadmap R6e1, ADR 0072): the help, the version, flags
/// it does not know or that lack a value, numbers that are not a `u64`, the
/// refusals of --strict and `dir/...` read the same as in the Rust driver.
#[test]
fn arguments_are_read_as_the_rust_driver_read_them() {
    let cases: Vec<Vec<String>> = [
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
    ]
    .iter()
    .map(|c| c.split_whitespace().map(String::from).collect())
    .collect();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{}", d.join("\n"));
    let (code, out, _) = run(&root(), &["version"], false);
    assert_eq!((code, out.trim()), (0, format!("kei {}", env!("CARGO_PKG_VERSION")).as_str()), "compiler/cli/driver.kei kei_version");
}

/// The record `kei spec-lock` writes: every package's entries, hashes and
/// texts are the same.
#[test]
fn spec_records_are_the_same() {
    same_output_everywhere("__spec-record");
}

/// The keys of the verification cache (compiler/cli/vkey.kei hashes the core
/// text exactly as src/vcache.rs hashes the AST).
#[test]
fn cache_keys_are_the_same() {
    same_output_everywhere("__cache-keys");
}

/// What `kei CMD PATH` and `kei CMD --kei PATH` print for every package and
/// example.
/// The inputs the solver gives `kei test`'s harness (roadmap R6d5).
#[test]
fn solver_seeds_are_the_same() {
    same_output_everywhere("__seeds");
}

fn same_output_everywhere(cmd: &str) {
    let mut paths: Vec<String> = vec![];
    paths.extend(dirs("std"));
    paths.extend(dirs("tests"));
    paths.extend(dirs("examples"));
    paths.extend(files("examples", "kei"));
    paths.extend(dirs("compiler"));
    let mut diffs = vec![];
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    let chunks: Vec<Vec<String>> = (0..n).map(|i| paths.iter().skip(i).step_by(n).cloned().collect()).collect();
    std::thread::scope(|s| {
        let hs: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(move || {
                    let mut out = vec![];
                    for p in chunk {
                        let r = run(&root(), &[cmd, &p], false);
                        let k = run(&root(), &[cmd, "--kei", &p], false);
                        if r != k {
                            out.push(p);
                        }
                    }
                    out
                })
            })
            .collect();
        for h in hs {
            diffs.extend(h.join().unwrap());
        }
    });
    assert!(paths.len() > 100, "{}", paths.len());
    assert!(diffs.is_empty(), "`kei {cmd}` differs for {diffs:?} (compare `kei {cmd} [--kei] PATH`)");
}

const LIB: &str = r#"pub struct Range { lo: Int, hi: Int }

pub enum Shape { Dot, Box(Int, Int) }

pub type Small = Int where self >= 0 && self < 10

spec fn below(xs: [Int], m: Int) -> Bool {
    return forall i in 0..len(xs): xs[i] <= m
}

pub fn is_small(x: Int) -> Bool {
    return 0 <= x && x < 10
}

pub fn label(s: Shape) -> Str {
    return "shape \"q\"\té"
}

pub fn max_of(xs: [Int]) -> Int
    requires len(xs) > 0
    ensures below(xs, result)
    ensures exists i in 0..len(xs): xs[i] == result
{
    var best = xs[0]
    var i = 1
    while i < len(xs)
        invariant 1 <= i && i <= len(xs)
        invariant forall j in 0..i: xs[j] <= best
        invariant exists j in 0..i: xs[j] == best
        decreases len(xs) - i
    {
        if xs[i] > best {
            best = xs[i]
        }
        i = i + 1
    }
    return best
}

pub fn apply(xs: [Int]) -> [Int] {
    return arrays.map(xs, fn(x: Int) -> Int { return x + 1 })
}

example biggest {
    assert max_of([3, 9, 4]) == 9
}
"#;

/// Why a record is not JSON is said by each parser in its own words.
fn parse_error((code, out, err): (i32, String, String)) -> (i32, String, String) {
    let cut = |s: String| -> String {
        s.lines()
            .map(|l| match l.find("is not a valid record: ") {
                Some(i) => format!("{}is not a valid record: …{}", &l[..i], if l.ends_with("\",") { "\"," } else { "" }),
                None => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    (code, cut(out), cut(err))
}

/// `kei check` on a frozen package, after changes that the record allows
/// and changes that it stops, and with damaged or misplaced records.
#[test]
fn frozen_packages_are_checked_the_same_way() {
    let dir = std::env::temp_dir().join(format!("kei-cli-port-lock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("kei.mod"), "module example.com/t\n").unwrap();
    let lib = LIB.replace("\\u00e9", "\u{e9}").replace("pub struct Range", "import \"std/arrays\"\n\npub struct Range");
    std::fs::write(dir.join("lib/lib.kei"), &lib).unwrap();
    let (code, _, err) = run(&dir, &["spec-lock", "lib"], true);
    assert_eq!(code, 0, "{err}");
    let record = std::fs::read_to_string(dir.join("lib/kei.spec")).unwrap();
    let mut seen = 0;
    let mut diffs = vec![];
    let mut compare = |what: &str| {
        for json in [false, true] {
            let args: &[&str] = if json { &["check", "lib", "--json"] } else { &["check", "lib"] };
            let r = parse_error(run(&dir, args, true));
            let k = parse_error(run(&dir, args, false));
            seen += 1;
            if r != k {
                diffs.push(format!("{what}:\n  rust: {r:?}\n  kei:  {k:?}"));
            }
        }
    };
    compare("unchanged");
    for (from, to) in [
        ("        if xs[i] > best {", "        if xs[i] >= best {"),
        ("    ensures exists i in 0..len(xs): xs[i] == result\n", ""),
        ("    return forall i in 0..len(xs): xs[i] <= m", "    return forall i in 0..len(xs): xs[i] < m + 1"),
        ("assert max_of([3, 9, 4]) == 9", "assert max_of([3, 9, 4]) >= 4"),
        ("assert max_of([3, 9, 4]) == 9", "assert max_of([3,9,4]) == 9 // same"),
        ("pub struct Range { lo: Int, hi: Int }", "pub struct Range { lo: Int, hi: Int, step: Int }"),
        ("pub enum Shape { Dot, Box(Int, Int) }", "pub enum Shape { Dot, Box(Int, Int), Ring(Int) }"),
        ("self >= 0 && self < 10", "self >= 0 && self < 11"),
        ("example biggest", "pub fn extra() -> Int {\n    return 1\n}\n\nexample biggest"),
        ("pub fn is_small", "fn is_small"),
        ("\"shape \\\"q\\\"", "\"shape \\\"r\\\""),
        ("return x + 1", "return x + 2"),
    ] {
        assert!(lib.contains(from), "{from}");
        std::fs::write(dir.join("lib/lib.kei"), lib.replacen(from, to, 1)).unwrap();
        compare(to);
    }
    std::fs::write(dir.join("lib/lib.kei"), &lib).unwrap();
    for (what, text) in [
        ("not JSON", "{ not json"),
        ("another version", r#"{"kei_spec_version": 2}"#),
        ("no list", r#"{"kei_spec_version": 1, "functions": []}"#),
        ("no hash", r#"{"kei_spec_version": 1, "functions": [{"name": "f"}], "definitions": [], "types": []}"#),
        ("empty", r#"{"kei_spec_version": 1, "functions": [], "definitions": [], "types": []}"#),
    ] {
        std::fs::write(dir.join("lib/kei.spec"), text).unwrap();
        compare(what);
    }
    std::fs::write(dir.join("lib/kei.spec"), &record).unwrap();
    // one file of a frozen package, and a file frozen on its own beside
    // a directory that is not
    for args in [&["check", "lib/lib.kei"][..], &["check", "lib/lib.kei", "--json"][..]] {
        let r = run(&dir, args, true);
        let k = run(&dir, args, false);
        seen += 1;
        if r != k {
            diffs.push(format!("{args:?}:\n  rust: {r:?}\n  kei:  {k:?}"));
        }
    }
    std::fs::create_dir_all(dir.join("one")).unwrap();
    std::fs::write(dir.join("one/a.kei"), "pub fn f() -> Int {\n    return 1\n}\n").unwrap();
    let (code, _, err) = run(&dir, &["spec-lock", "one/a.kei"], true);
    assert_eq!(code, 0, "{err}");
    for args in [&["check", "one"][..], &["check", "one/a.kei"][..], &["check", "one/a.kei", "--json"][..]] {
        let r = run(&dir, args, true);
        let k = run(&dir, args, false);
        seen += 1;
        if r != k {
            diffs.push(format!("{args:?}:\n  rust: {r:?}\n  kei:  {k:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(seen > 30, "{seen}");
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(st.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&st.stderr));
}

/// What `kei new`, `kei mod` and `kei get` print and write, in a sandbox
/// with a local git "remote": one run with the Rust commands, one with the
/// Kei commands, compared step by step with the sandbox path left out.
fn module_session(root: &Path, front: &str, rust: bool) -> Vec<String> {
    let _ = Command::new("chmod").args(["-R", "u+w"]).arg(root).status();
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let write = |p: &str, text: &str| {
        let f = root.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    };
    // the "remote": example.org/acme/mathx with tags v1.2.0 and v1.3.0
    write("src/kei.mod", "module example.org/acme/mathx\n\nkei 0.1\n");
    write(
        "src/mathx.kei",
        "pub fn triple(x: Int) -> Int\n    requires -1000 <= x && x <= 1000\n    ensures result == 3 * x\n{\n    return x + x + x\n}\n",
    );
    let src = root.join("src");
    git(&src, &["init", "-q"]);
    git(&src, &["add", "-A"]);
    git(&src, &["commit", "-qm", "v1.2.0"]);
    git(&src, &["tag", "v1.2.0"]);
    write(
        "src/mathx.kei",
        "pub fn triple(x: Int) -> Int\n    requires -1000 <= x && x <= 1000\n    ensures result == 3 * x\n{\n    return 3 * x\n}\n",
    );
    git(&src, &["commit", "-qam", "v1.3.0"]);
    git(&src, &["tag", "v1.3.0"]);
    std::fs::create_dir_all(root.join("remote/example.org/acme")).unwrap();
    git(root, &["clone", "-q", "--bare", "src", "remote/example.org/acme/mathx"]);
    write("app/kei.mod", "module example.com/app\n\nkei 0.1\n");
    write("app/main.kei", "import \"example.org/acme/mathx\"\n\nfn main(io: Io) {\n    println(io, mathx.triple(14))\n}\n");
    write("odd/main.kei", "import \"elsewhere\"\n\nfn main() {\n}\n");
    write("odd/kei.mod", "module example.com/odd\n");
    write("broken/kei.mod", "module\n");
    std::fs::create_dir_all(root.join("empty")).unwrap();
    let mut log = vec![];
    let tag = root.display().to_string();
    let mut step = |dir: &str, args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kei"));
        cmd.args(args)
            .current_dir(root.join(dir))
            .env("KEI_HOME", root.join("home"))
            .env("KEI_FRONT", front)
            .env("KEI_GIT_BASE", format!("file://{}/", root.join("remote").display()));
        if rust {
            cmd.env("KEI_RUST_CLI", "1");
        } else {
            cmd.env_remove("KEI_RUST_CLI");
        }
        let out = cmd.output().expect("run kei");
        let clean = |b: &[u8]| String::from_utf8_lossy(b).replace(&tag, "<root>");
        let file = |p: &str| std::fs::read_to_string(root.join(dir).join(p)).unwrap_or_else(|_| "(none)".into());
        log.push(format!(
            "{dir}$ kei {}\nexit {:?}\nstdout {}\nstderr {}\nkei.mod {}\nkei.sum {}",
            args.join(" "),
            out.status.code(),
            clean(&out.stdout),
            clean(&out.stderr),
            file("kei.mod"),
            file("kei.sum")
        ));
    };
    step(".", &["new"]);
    step(".", &["new", "hello"]);
    step(".", &["new", "hello"]);
    step(".", &["new", "nested/dir/"]);
    step("empty", &["mod", "init", "../bad"]);
    step("empty", &["mod", "init", "example.com/empty"]);
    step("empty", &["mod", "init", "example.com/empty"]);
    step("empty", &["mod"]);
    step("empty", &["mod", "bogus"]);
    step(".", &["mod", "graph"]);
    step("app", &["check", "."]);
    step("app", &["mod", "verify"]);
    step("app", &["mod", "tidy"]);
    step("app", &["mod", "tidy"]);
    step("app", &["check", "."]);
    step("app", &["check", ".", "--json"]);
    step("app", &["get", "example.org/acme/mathx@v1.2.0"]);
    step("app", &["get", "example.org/acme/mathx@v1.2.0"]);
    step("app", &["get", "example.org/acme/mathx"]);
    step("app", &["get", "example.org/acme/nothing"]);
    step("app", &["get", "../x"]);
    step("app", &["get"]);
    step("app", &["mod", "graph"]);
    step("app", &["mod", "download"]);
    step("app", &["mod", "verify"]);
    // a changed module in the cache, and a kei.sum entry gone
    let cached = root.join("home/pkg/mod/example.org/acme/mathx@v1.3.0/mathx.kei");
    let _ = Command::new("chmod").args(["-R", "u+w"]).arg(root.join("home/pkg")).status();
    std::fs::write(&cached, "pub fn triple(x: Int) -> Int {\n    return 0\n}\n").unwrap();
    step("app", &["mod", "verify"]);
    step("app", &["check", "."]);
    step("app", &["check", ".", "--json"]);
    write("app/kei.sum", "");
    step("app", &["check", "main.kei"]);
    write("rep/kei.mod", "module example.com/rep\n\nrequire example.org/acme/mathx v1.3.0\nreplace example.org/acme/mathx => ../src\n");
    write("rep/main.kei", "import \"example.org/acme/mathx\"\n\nfn main(io: Io) {\n    println(io, mathx.triple(2))\n}\n");
    step("rep", &["check", "."]);
    step("rep", &["mod", "verify"]);
    step("rep", &["mod", "tidy"]);
    step("rep", &["get", "example.org/acme/mathx"]);
    write("rep/kei.mod", "module example.com/rep\n\nrequire example.org/acme/mathx v1.3.0\nreplace example.org/acme/mathx => ../gone\n");
    step("rep", &["check", "."]);
    step("odd", &["mod", "tidy"]);
    step("odd", &["check", "."]);
    step("broken", &["check", "."]);
    step("broken", &["mod", "verify"]);
    log
}

#[test]
fn module_commands_print_and_write_what_the_rust_commands_did() {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).arg("__front").output().expect("run kei");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let front = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let base = std::env::temp_dir().join(format!("kei-cli-port-mod-{}", std::process::id()));
    let r = module_session(&base.join("x"), &front, true);
    let k = module_session(&base.join("x"), &front, false);
    let _ = Command::new("chmod").args(["-R", "u+w"]).arg(&base).status();
    let _ = std::fs::remove_dir_all(&base);
    if std::env::var("KEI_SHOW_SESSION").is_ok() {
        eprintln!("{}", k.join("\n----\n"));
    }
    assert_eq!(r.len(), k.len());
    let diffs: Vec<String> = r.iter().zip(&k).filter(|(a, b)| a != b).map(|(a, b)| format!("rust:\n{a}\nkei:\n{b}\n")).collect();
    assert!(diffs.is_empty(), "{} of {} steps differ:\n{}", diffs.len(), r.len(), diffs.join("\n"));
}

/// `kei verify --spec-check` (roadmap R6d11): the same probes give the same
/// report.
#[test]
fn spec_check_reports_what_the_rust_command_reported() {
    let mut cases = vec![];
    let mut paths = files("tests/spec_quality", "kei");
    paths.extend(["examples/bank.kei".to_string(), "std/math".to_string(), "tests/fix/fntypo.broken".to_string()]);
    for p in &paths {
        for flags in [&[][..], &["--json"]] {
            let mut a = vec!["verify".to_string(), "--spec-check".to_string()];
            a.extend(flags.iter().map(|f| f.to_string()));
            a.push(p.clone());
            cases.push(a);
        }
    }
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

/// The output of `kei verify --stability` without the solver times, which
/// differ from run to run.
fn without_times(s: &str) -> String {
    let mut out = String::new();
    for l in s.lines().filter(|l| !l.starts_with("  slowest ")) {
        let mut l = l.to_string();
        if let (Some(a), Some(b)) = (l.find(" runs ("), l.rfind("s)")) {
            if a < b {
                l.replace_range(a + 6..b + 2, "(T)");
            }
        }
        for key in ["\"min_seconds\":", "\"max_seconds\":"] {
            let mut from = 0;
            while let Some(k) = l[from..].find(key).map(|k| k + from + key.len()) {
                let end = l[k..].find([',', '}']).map_or(l.len(), |e| e + k);
                l.replace_range(k..end, "T");
                from = k;
            }
        }
        out.push_str(&l);
        out.push('\n');
    }
    out
}

/// `kei verify --stability N` (roadmap R6d11): the same statuses and
/// counts in every run, and the same report around the times.
#[test]
fn stability_reports_what_the_rust_command_reported() {
    let mut paths = files("tests/spec_quality", "kei");
    paths.extend(["examples/bank.kei".to_string(), "std/math".to_string(), "tests/fix/fntypo.broken".to_string()]);
    let mut d = vec![];
    for p in &paths {
        for flags in [&["--stability", "2"][..], &["--stability", "3", "--json"]] {
            let mut a: Vec<&str> = vec!["verify"];
            a.extend(flags);
            a.push(p);
            let (rc, rout, rerr) = run(&root(), &a, true);
            let (kc, kout, kerr) = run(&root(), &a, false);
            if rc != kc || without_times(&rout) != without_times(&kout) || without_times(&rerr) != without_times(&kerr) {
                d.push(format!("kei {}:\n  rust: {rc} {rout:?} {rerr:?}\n  kei:  {kc} {kout:?} {kerr:?}", a.join(" ")));
            }
        }
    }
    assert!(d.is_empty(), "{} differ:\n{}", d.len(), d.join("\n"));
}

/// `kei cert` (roadmap R6d12): the same certificate, byte for byte.
#[test]
fn cert_writes_what_the_rust_command_wrote() {
    let mut cases = vec![];
    for p in [
        "examples/bank.kei",
        "examples/recursion.kei",
        "examples/twophase.kei",
        "examples/tested.kei",
        "tests/secret/ok.kei",
        "tests/counterexample/values.kei",
        "std/math",
        "tests/fix/fntypo.broken",
    ] {
        cases.push(vec!["cert".to_string(), p.to_string()]);
    }
    for p in files("tests/spec_quality", "kei") {
        cases.push(vec!["cert".to_string(), "--spec-check".to_string(), p]);
    }
    cases.push(vec!["cert".to_string(), "--depth".to_string(), "3".to_string(), "examples/twophase.kei".to_string()]);
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

#[test]
fn cert_diff_reports_what_the_rust_command_reported() {
    use serde_json::json;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cert-diff-port");
    std::fs::create_dir_all(&dir).unwrap();
    let f = |name: &str, level: &str, caps: serde_json::Value, decl: Vec<u32>, hash: &str, body: &str| {
        json!({"name": name, "kind": "function", "level": level, "contract": {"hash": hash}, "body_hash": body,
            "capabilities": caps, "declassifies": decl})
    };
    let old = json!({
        "path": "app", "escapes": [], "trusted_externs": [{"name": "sys_a", "evidence": "tested(1000, 42)"}],
        "spec_lock": {"file": "kei.spec.lock", "hash": "aa"},
        "definitions": [{"name": "sorted", "hash": "11"}, {"name": "ok", "hash": "22"}],
        "protocols": [{"name": "TwoPhase", "assurance": "proved"}],
        "functions": [
            f("credit", "proved+tested", json!([]), vec![], "c1", "b1"),
            f("withdraw", "proved", json!(["Fs"]), vec![], "c2", "b2"),
            f("show", "tested", json!([]), vec![3], "c3", "b3"),
            f("gone", "proved", json!([]), vec![], "c4", "b4"),
            f("root", "proved", json!(["Io"]), vec![], "c5", "b5"),
        ],
    });
    let new = json!({
        "path": "app", "escapes": [{"kind": "diverging_loop", "name": "serve"}],
        "trusted_externs": [{"name": "sys_a", "evidence": "untested: no test result"}, {"name": "sys_b", "evidence": "failed: boom"}, "sys_c"],
        "definitions": [{"name": "sorted", "hash": "12"}, {"name": "ok", "hash": "22"}],
        "protocols": [{"name": "TwoPhase", "assurance": "bounded"}],
        "functions": [
            f("credit", "tested", json!([]), vec![], "c1x", "b1"),
            f("withdraw", "proved+tested", json!(["Fs", "Net", "Clock"]), vec![7], "c2", "b2"),
            f("show", "tested", json!([]), vec![3], "c3", "b3x"),
            f("root", "proved", json!(["Io", "Fs"]), vec![], "c5", "b5"),
            f("fresh", "proved", json!([]), vec![1, 2], "c6", "b6"),
        ],
    });
    let mut pre_v10 = old.clone();
    pre_v10.as_object_mut().unwrap().remove("escapes");
    let other =
        json!({"path": "lib", "spec_lock": {"hash": "bb"}, "escapes": [], "functions": [f("x", "proved", json!(null), vec![], "h", "b")]});
    let write = |name: &str, certs: &[&serde_json::Value]| {
        let text: String = certs.iter().map(|c| serde_json::to_string_pretty(c).unwrap() + "\n").collect();
        std::fs::write(dir.join(name), text).unwrap();
        dir.join(name).to_str().unwrap().to_string()
    };
    let (o, n) = (write("old.json", &[&old, &other]), write("new.json", &[&new]));
    let p = write("pre_v10.json", &[&pre_v10]);
    let e = write("empty.json", &[]);
    let missing = dir.join("missing.json").to_str().unwrap().to_string();
    let mut cases = vec![];
    for (a, b) in [(&o, &n), (&n, &o), (&o, &o), (&p, &n), (&e, &n), (&n, &e), (&missing, &n)] {
        for json in [false, true] {
            let mut args = vec!["cert".to_string(), "--diff".to_string(), a.clone(), b.clone()];
            if json {
                args.push("--json".to_string());
            }
            cases.push(args);
        }
    }
    cases.push(vec!["cert".to_string(), "--diff".to_string(), o.clone()]);
    let n = cases.len();
    let d = differences(&root(), cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

#[test]
fn fmt_spec_and_doc_print_what_the_rust_commands_printed() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt-doc-port");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/sub")).unwrap();
    std::fs::create_dir_all(dir.join("bad")).unwrap();
    std::fs::create_dir_all(dir.join("pages")).unwrap();
    std::fs::write(dir.join("app/main.kei"), "// Package app.\npub fn  f(x:Int)->Int{ return x }\n").unwrap();
    std::fs::write(dir.join("app/sub/s.kei"), "/// A pair.\npub struct S {\n    a: Int,\n}\n").unwrap();
    std::fs::write(dir.join("bad/q.kei"), "fn (\n").unwrap();
    std::fs::write(dir.join("pages/README.md"), "old\n").unwrap();
    std::fs::write(dir.join("pages/extra.md"), "x\n").unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["spec"],
        vec!["spec", "--skill"],
        vec!["spec", "--json"],
        vec!["spec", "--skill", "--json"],
        vec!["fmt", "--check", "."],
        vec!["fmt", "--check", "--json", "app/..."],
        vec!["fmt", "--stdout", "app/main.kei"],
        vec!["fmt", "--stdout", "bad/q.kei"],
        vec!["fmt", "--check", "missing"],
        vec!["fmt", "--wat"],
        vec!["doc", "std"],
        vec!["doc", "--html", "std/strings"],
        vec!["doc", "--private", "app/..."],
        vec!["doc", "app/main.kei"],
        vec!["doc", "bad"],
        vec!["doc", "missing"],
        vec!["doc", "std/missing"],
        vec!["doc", "--check"],
        vec!["doc", "app/...", "-o", "pages", "--check"],
    ];
    let cases = cases.into_iter().map(|c| c.into_iter().map(String::from).collect()).collect::<Vec<_>>();
    let n = cases.len();
    let d = differences(&dir, cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

#[test]
fn review_reports_what_the_rust_command_reported() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("review-port");
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["lib", "app", "progs"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let lib = "// Package lib.\n\npub spec fn double(x: Int) -> Int {\n    return x + x\n}\n\npub spec fn old_def(x: Int) -> Int {\n    return x\n}\n\n\
pub fn fee(amount: Int) -> Int\n    requires 0 <= amount && amount <= 1000000\n    ensures result >= 0\n{\n    return amount / 100\n}\n\n\
pub fn twice(x: Int) -> Int\n    requires 0 <= x && x <= 1000\n    ensures result == double(x)\n{\n    return add(x, x)\n}\n\n\
fn add(a: Int, b: Int) -> Int\n    requires 0 <= a && a <= 1000 && 0 <= b && b <= 1000\n    ensures result == a + b\n{\n    return a + b\n}\n\n\
fn rate(a: Int) -> Int\n    requires 0 <= a && a <= 1000\n    ensures result >= 0\n{\n    return a / 10\n}\n\n\
pub fn cost(a: Int) -> Int\n    requires 0 <= a && a <= 1000\n    ensures result >= 0\n{\n    return rate(a)\n}\n\n\
pub fn gone(x: Int) -> Int\n    ensures result == x\n{\n    return x\n}\n\n\
pub fn shout(io: Io, s: Str) {\n    let t = s\n}\n\nexample fee_small {\n    assert fee(500) >= 0\n}\n";
    std::fs::write(dir.join("lib/lib.kei"), lib).unwrap();
    std::fs::write(dir.join("app/main.kei"), "fn sq(x: Int) -> Int\n    requires 0 <= x && x <= 1000\n    ensures result == x * x\n{\n    return x * x\n}\n\nfn main(io: Io) {\n    let y = sq(3)\n}\n").unwrap();
    std::fs::write(dir.join("progs/a.kei"), "fn main(io: Io) { }\n").unwrap();
    std::fs::write(dir.join("progs/b.kei"), "fn main(io: Io) { }\n").unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "base"]);
    git(&dir, &["checkout", "-qb", "feature"]);
    let changed = lib
        .replace("return x + x", "return 2 * x")
        .replace("return amount / 100", "return amount / 50")
        .replace("    return a + b", "    return b + a")
        .replace("return a / 10", "return a / 5")
        .replace("pub spec fn old_def", "pub spec fn new_def")
        .replace("pub fn gone(x: Int) -> Int\n    ensures result == x", "pub fn fresh(x: Int) -> Int\n    ensures result == x")
        .replace("    let t = s\n", "    let t = s + \"!\"\n");
    std::fs::write(dir.join("lib/lib.kei"), changed).unwrap();
    std::fs::write(dir.join("app/main.kei"), "fn sq(x: Int) -> Int\n    requires 0 <= x && x <= 1000\n    ensures result == x * x\n{\n    return x * x + 0\n}\n\nfn main(io: Io) {\n    let y = sq(3)\n}\n").unwrap();
    std::fs::write(dir.join("progs/a.kei"), "fn main(io: Io) { let z = 1 }\n").unwrap();
    git(&dir, &["commit", "-qam", "change"]);
    std::fs::write(dir.join("app/extra.kei"), "fn extra() -> Int { return 1 }\n").unwrap();
    std::fs::write(
        dir.join("progs/b.spec"),
        r#"{"functions": [{"name": "main", "hash": "ab", "text": ["fn main(io: Io)"]}], "definitions": [], "types": []}"#,
    )
    .unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["review", "--base", "main"],
        vec!["review", "--base", "main", "--json"],
        vec!["review", "--base", "main", "--markdown"],
        vec!["review", "--base", "main", "app/", "progs/a.kei"],
        vec!["review", "--base", "nope"],
        vec!["review", "--base"],
        vec!["review", "--wat"],
    ];
    let cases = cases.into_iter().map(|c| c.into_iter().map(String::from).collect()).collect::<Vec<_>>();
    let n = cases.len();
    let d = differences(&dir, cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
}

#[test]
fn outputs_and_mcp_answer_what_the_rust_commands_answered() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("outputs-mcp-port");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.kei"),
        "fn fee(amount: Int, vip: Bool) -> Int\n    requires 0 <= amount && amount <= 1000000\n{\n    if vip {\n        return 0\n    }\n    return amount / 100\n}\n\n\
fn f(x: Int) -> Int\n    requires x < 100\n    ensures result > x\n{\n    return x + 1\n}\n\nfn shout(io: Io) { }\n\n\
example fees {\n    assert fee(500, false) == 5\n    assert fee(-0, true) == 0\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("seeds.json"), r#"{"fee": [[7, 0], [1000, 1], [3]]}"#).unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["__outputs", "a.kei", "fee", "shout", "nope"],
        vec!["__outputs", "a.kei", "--seeds", "seeds.json", "fee"],
        vec!["__outputs", "a.kei", "--seeds", "missing.json", "fee"],
        vec!["__outputs", "missing.kei", "fee"],
    ];
    let cases = cases.into_iter().map(|c| c.into_iter().map(String::from).collect()).collect::<Vec<_>>();
    let n = cases.len();
    let d = differences(&dir, cases);
    assert!(d.is_empty(), "{} of {n} differ:\n{}", d.len(), d.join("\n"));
    // the same requests to both servers
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":"s","method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"kei://docs/agents"}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"kei://spec"}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{"uri":"kei://nope"}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"kei_check","arguments":{"path":"a.kei"}}}"#,
        r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"kei_verify","arguments":{"path":"a.kei","timeout_ms":99999}}}"#,
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"kei_check","arguments":{"path":"../x"}}}"#,
        r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"kei_check","arguments":{"path":"/etc"}}}"#,
        r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"kei_explain","arguments":{"code":"K0301"}}}"#,
        r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"kei_explain","arguments":{"code":"x"}}}"#,
        r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"kei_build","arguments":{"path":"a.kei","output":"a.kei"}}}"#,
        r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"kei_fmt","arguments":{"path":"...","check":true}}}"#,
        r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"nope"}}"#,
        r#"{"jsonrpc":"2.0","id":16,"method":"nope"}"#,
        r#"{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"kei_check","arguments":{"path":"missing.kei"}}}"#,
    ]
    .join("\n")
        + "\n";
    let serve = |rust: bool| -> String {
        use std::io::Write;
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kei"));
        cmd.arg("mcp").current_dir(&dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        if rust {
            cmd.env("KEI_RUST_CLI", "1");
        } else {
            cmd.env_remove("KEI_RUST_CLI");
        }
        let mut child = cmd.spawn().expect("kei mcp");
        child.stdin.take().unwrap().write_all(requests.as_bytes()).unwrap();
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
    };
    let (r, k) = (serve(true), serve(false));
    assert_eq!(r.lines().count(), 18);
    for (a, b) in r.lines().zip(k.lines()) {
        assert_eq!(a, b);
    }
}

/// One message of `kei lsp`: `Content-Length: N`, an empty line, N bytes.
fn lsp_read(r: &mut impl std::io::BufRead) -> Option<serde_json::Value> {
    let mut len = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse().ok()?;
        }
    }
    let mut buf = vec![0; len];
    std::io::Read::read_exact(r, &mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

/// An editor session against `kei lsp`: open a file of a package and wait
/// for its diagnostics, then ask about it, save a file of another program
/// and stop. Every message the server sent, in a canonical order (the Rust
/// server publishes the files of a package in hash order).
fn lsp_session(dir: &Path, rust: bool, requests: &[serde_json::Value]) -> Vec<String> {
    use std::io::Write;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kei"));
    cmd.arg("lsp").current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
    if rust {
        cmd.env("KEI_RUST_CLI", "1");
    } else {
        cmd.env_remove("KEI_RUST_CLI");
    }
    let mut child = cmd.spawn().expect("kei lsp");
    let mut stdin = child.stdin.take().unwrap();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut send = |v: &serde_json::Value| {
        let body = v.to_string();
        write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        stdin.flush().unwrap();
    };
    let mut got = vec![];
    let mut wait_for = |got: &mut Vec<String>, done: &dyn Fn(&serde_json::Value) -> bool| loop {
        let m = lsp_read(&mut out).expect("the server stopped");
        got.push(m.to_string());
        if done(&m) {
            return;
        }
    };
    for r in requests {
        send(r);
        if r["method"] == "textDocument/didOpen" || r["method"] == "textDocument/didSave" {
            // the analysis has answered once the opened file has its diagnostics
            let uri = r["params"]["textDocument"]["uri"].clone();
            wait_for(&mut got, &|m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri);
        } else if r.get("id").is_some() {
            let id = r["id"].clone();
            wait_for(&mut got, &|m| m["id"] == id);
        }
    }
    send(&serde_json::json!({"jsonrpc": "2.0", "method": "exit"}));
    drop(stdin);
    assert!(child.wait().unwrap().success());
    got.sort();
    got
}

#[test]
fn lsp_answers_what_the_rust_server_answered() {
    use serde_json::json;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lsp-port");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pkg")).unwrap();
    std::fs::write(dir.join("kei.mod"), "module example.com/lsp\n\nkei 0.1\n").unwrap();
    std::fs::write(
        dir.join("pkg/a.kei"),
        "// Größe: a comment with characters outside ASCII 😀\nfn add(a: Int, b: Int) -> Int\n    requires 0 <= a && a <= 100 && -100 <= b && b <= 100\n    ensures result >= a\n{\n    return a + b\n}\n\n\
pub struct Point {\n    x: Int,\n    y: Int,\n}\n\npub enum Shape {\n    Dot,\n    Circle(Int),\n}\n\npub type Small = Int where 0 <= self && self <= 9\n\n\
spec fn twice(n: Int) -> Int {\n    return 2 * n\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("pkg/b.kei"),
        "fn use_it(p: Point, s: Shape) -> Int {\n    let q = p.x\n    let r = add(1, 2)\n    if s is Circle {\n        return q\n    }\n    return r\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("habit.kei"), "fn main(io: Io) {\n    let mut total = 1\n    println(io, total)\n}\n").unwrap();
    let file_uri = |p: &str| format!("file://{}", dir.join(p).canonicalize().unwrap().display());
    let (a, b, h) = (file_uri("pkg/a.kei"), file_uri("pkg/b.kei"), file_uri("habit.kei"));
    let at = |id: i64, method: &str, uri: &str, line: u32, ch: u32| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": {"textDocument": {"uri": uri}, "position": {"line": line, "character": ch}}});
    let mut requests = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"processId": null, "capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": b, "languageId": "kei", "version": 1, "text": std::fs::read_to_string(dir.join("pkg/b.kei")).unwrap()}}}),
    ];
    let mut id = 10;
    for (uri, line, ch) in [
        (&b, 0, 4),
        (&b, 0, 15),
        (&b, 0, 25),
        (&b, 1, 13),
        (&b, 2, 14),
        (&b, 3, 14),
        (&b, 4, 16),
        (&a, 1, 4),
        (&a, 9, 12),
        (&a, 14, 10),
        (&a, 19, 10),
        (&a, 21, 9),
        (&a, 0, 30),
        (&b, 7, 0),
    ] {
        for method in ["textDocument/hover", "textDocument/definition"] {
            requests.push(at(id, method, uri, line, ch));
            id += 1;
        }
    }
    requests.push(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": h, "languageId": "kei", "version": 1, "text": ""}}}));
    requests.push(json!({"jsonrpc": "2.0", "id": 90, "method": "textDocument/codeAction", "params": {"textDocument": {"uri": h}, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 5, "character": 0}}, "context": {"diagnostics": []}}}));
    requests.push(json!({"jsonrpc": "2.0", "id": 91, "method": "textDocument/codeAction", "params": {"textDocument": {"uri": a}, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 30, "character": 0}}, "context": {"diagnostics": []}}}));
    requests.push(json!({"jsonrpc": "2.0", "id": 92, "method": "nope"}));
    requests.push(json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 3}}));
    requests.push(json!({"jsonrpc": "2.0", "id": 93, "method": "shutdown"}));
    let (r, k) = (lsp_session(&dir, true, &requests), lsp_session(&dir, false, &requests));
    assert!(r.len() > 30, "{r:?}");
    let diff: Vec<String> = r.iter().zip(&k).filter(|(x, y)| x != y).map(|(x, y)| format!("rust: {x}\nkei:  {y}")).collect();
    assert!(diff.is_empty() && r.len() == k.len(), "{} of {} differ:\n{}", diff.len(), r.len(), diff.join("\n"));
}
