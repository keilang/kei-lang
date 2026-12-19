//! `kei`: the Kei compiler driver and package manager.

// Diagnostics are large but only built on the cold error path.
#![allow(clippy::result_large_err)]

mod ast;
mod astdump;
mod astparse;
mod codegen;
mod diag;
mod doc;
mod explore;
mod fixes;
mod fmt;
mod front;
mod infer;
mod lean;
mod loader;
mod lsp;
mod mcp;
mod modsys;
mod names;
mod pretty;
mod protocols;
mod review;
mod spec;
mod speclock;
mod specq;
mod vcache;
mod verify;

use ast::{FnKind, Program};
use diag::Diag;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "kei - a verifiable, single-binary language (prototype)

usage: kei <command> [path] [flags]
  path is a .kei file or a package directory (default: .);
  `dir/...` runs check/verify/test/cert on every package below dir

build and check:
  kei check  [path] [--json]                  parse and type-check
  kei verify [path] [--json] [--timeout MS]   prove contracts with the SMT solver
                                              (each counterexample is run to confirm it; --no-replay skips,
                                              --save-regressions keeps confirmed inputs for `kei test`;
                                              failing loops get proved invariant candidates, --no-suggest skips)
  kei verify [path] --stability N [--json]    prove N times under different solver seeds and fact
                                              orders; fails when a result changes between runs
  kei verify [path] --spec-check [--json]     check the contracts themselves: contradictory requires,
                                              ensures that ask nothing, body mutations that still verify
  kei test   [path] [--json] [-n N] [--seed S]
                                              property-based tests generated from contracts
  kei test   [path] --simulate [-n N] [--seed S] [--json]
                                              run main N times (default 1000) on a deterministic
                                              scheduler: seeded task order, virtual clock, in-memory
                                              network; a failing seed replays the same interleaving
  kei check-protocol [path] [--depth N] [--max-states N] [--sequences N] [--steps N] [--seed S] [--json]
                                              explore the states of each `protocol` (default 10
                                              actions deep): invariants, actions never taken, and
                                              guards that no invariant needs; run random action
                                              sequences (default 10000 of 20) on each `actor` and
                                              its protocol side by side
  kei build  [path] [-o OUT] [--target TRIPLE] [--cpu CPU] [--allow-tested] [--no-verify] [--emit-c]
                                              verify, then compile to a static native binary
                                              (portable by default: x86-64-v2 / baseline; --cpu native
                                              tunes for this machine)
  kei run    [path] [build flags]             build and run
  kei cert   [path] [--spec-check]            verification certificate (proof + tests) as JSON;
                                              --spec-check adds each function's spec quality
  kei cert --diff OLD.json NEW.json           list assurance changes between two certificates;
                                              fails when a level drops or a new escape appears
  kei export-lean [path]                      write the obligations the solver left undecided as Lean 4
                                              theorems (lean/ beside the package); with KEI_LEAN or lake on
                                              the PATH, verify/build/cert check the proofs and count them
                                              as proved(lean)
  kei spec-lock [path] [--json]               freeze the contracts of public functions, examples, the
                                              definitions they use and public types in kei.spec
                                              (NAME.spec for a file); while it exists every command
                                              stops on a difference (K0604). Run it only after a
                                              human has reviewed the change
  kei review [PATH...] [--base REF] [--markdown | --json]
                                              what a human must read in a change (contract and
                                              spec changes, lowered assurance, escapes) and what
                                              the machine already checked, against REF's merge base
  kei fix    [path] [--dry-run] [--json]      apply the suggested fixes of check errors (`let mut` to
                                              `var`, a misspelled name, a missing `decreases`, ...)
  kei fmt    [PATH...] [--check] [--json]     lay out source files in the one Kei style
                                              (--check lists files that need it; --stdout FILE prints)
  kei doc    [PATH...] [--html] [-o DIR]      API pages: each declaration with its contract and comment
                                              (std for the standard library; --private adds non-pub
                                              declarations; --check compares with the pages in DIR)
  kei explain <CODE>                          explain a diagnostic code
  kei spec   [--skill] [--json]               the language reference for models and worked proof
                                              patterns (--skill prints an agent skill file)
  kei mcp                                     MCP server on stdio for AI agents (tools: check, verify,
                                              test, cert, build, fmt, review, explain;
                                              paths stay inside the cwd)
  kei lsp                                     Language Server Protocol on stdio for editors
                                              (diagnostics and counterexamples on save, hover,
                                              go to definition, quick fixes)

modules and packages:
  kei new <dir>                               create a new module with a hello-world program
  kei mod init <module-path>                  create kei.mod in the current directory
  kei get <module>[@version|@latest|@commit] add, upgrade or downgrade a dependency
  kei mod tidy                                add missing and remove unused requirements
  kei mod download                            download all requirements into the cache
  kei mod verify                              check cached modules against kei.sum
  kei mod graph                               print the module requirement graph

strict mode: --strict (or KEI_STRICT=1) refuses --no-verify, --allow-tested, a raised --timeout,
             protocol bounds below the defaults, and unproven properties

environment: KEI_Z3 (solver), KEI_CC (C compiler), KEI_CPU (default for --cpu),
             KEI_HOME (module cache, default ~/.kei),
             KEI_GIT_BASE (URL prefix for fetching modules, default https://)";

struct Opts {
    json: bool,
    timeout: u64,
    out: Option<String>,
    no_verify: bool,
    allow_tested: bool,
    target: Option<String>,
    emit_c: bool,
    cpu: Option<String>,
    n: u64,
    seed: u64,
    strict: bool,
    /// `kei verify --stability N`: prove N times under different solver seeds
    stability: u64,
    /// `kei verify --spec-check` / `kei cert --spec-check`: specification quality
    spec_check: bool,
    /// `kei verify --no-replay`: do not run counterexamples (roadmap X2)
    no_replay: bool,
    /// `kei verify --no-suggest`: do not look for loop invariants (roadmap X6)
    no_suggest: bool,
    /// `kei verify --save-regressions`: keep confirmed failing inputs
    save_regressions: bool,
    /// `kei fix --dry-run`: show the fixes without writing them
    dry_run: bool,
    /// `kei check-protocol --depth N --max-states N` (roadmap V7)
    depth: u64,
    max_states: u64,
    /// `--sequences N --steps N`: stateful testing of actors (roadmap V8)
    sequences: u64,
    steps: u64,
    /// `kei test --simulate`: run main under the deterministic scheduler (roadmap C4)
    simulate: bool,
}

impl Opts {
    /// Protocol or actor bounds below the defaults: an escape (ADR 0054).
    fn lowered_bounds(&self) -> bool {
        self.depth < protocols::DEFAULT_DEPTH
            || self.max_states < protocols::DEFAULT_MAX_STATES
            || self.sequences < protocols::DEFAULT_SEQUENCES
            || self.steps < protocols::DEFAULT_STEPS
    }

    fn bounds(&self) -> protocols::Bounds {
        protocols::Bounds { depth: self.depth, max_states: self.max_states, sequences: self.sequences, steps: self.steps, seed: self.seed }
    }
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            json: false,
            timeout: DEFAULT_TIMEOUT,
            out: None,
            no_verify: false,
            allow_tested: false,
            target: None,
            emit_c: false,
            cpu: None,
            n: 1000,
            seed: 42,
            stability: 0,
            spec_check: false,
            no_replay: false,
            no_suggest: false,
            save_regressions: false,
            dry_run: false,
            depth: protocols::DEFAULT_DEPTH,
            max_states: protocols::DEFAULT_MAX_STATES,
            sequences: protocols::DEFAULT_SEQUENCES,
            steps: protocols::DEFAULT_STEPS,
            simulate: false,
            strict: std::env::var("KEI_STRICT").map(|v| !v.is_empty() && v != "0").unwrap_or(false),
        }
    }
}

/// Default per-obligation solver timeout (ms). Raising it is an escape hatch:
/// it is recorded in the certificate and refused by `--strict`.
const DEFAULT_TIMEOUT: u64 = 10000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
        println!("{USAGE}");
        return;
    }
    // keifront is `kei` (roadmap R6e1, ADR 0072): it reads the arguments and
    // runs the command. The Rust commands below remain only for the
    // comparisons of KEI_RUST_CLI, KEI_RUST_CODEGEN and the Rust verifier,
    // and the internal commands that compare the two (`__vcs`, `__c`, ...).
    if !front::rust_cli()
        && !front::rust_codegen()
        && verify::kei_verifier()
        && (!args[0].starts_with("__") || ["__outputs", "__regen", "__seed"].contains(&args[0].as_str()))
    {
        let all: Vec<&str> = args.iter().map(String::as_str).collect();
        match front::kei_main(&all) {
            Ok(code) => exit(code),
            Err((mut d, files)) => {
                emit(&mut d, &files, false, json!({"ok": false}));
                exit(1)
            }
        }
    }
    let cmd = args[0].as_str();
    match cmd {
        "version" | "--version" | "-V" => {
            println!("kei {VERSION}");
            return;
        }
        "explain" if !front::rust_cli() => {
            let code = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match front::kei_cli_args(&["explain", code]) {
                Ok(c) => exit(c),
                Err((mut d, files)) => {
                    emit(&mut d, &files, false, json!({}));
                    exit(1)
                }
            }
        }
        "explain" => {
            let code = args.get(1).map(|s| s.as_str()).unwrap_or("");
            match diag::explain(code) {
                Some(t) => {
                    println!("{code}: {t}");
                    let rs = diag::reasons(code);
                    if !rs.is_empty() {
                        println!("\nreasons (the `reason` field of the JSON diagnostic):");
                        for (r, m) in rs {
                            println!("  {r}: {m}");
                        }
                    }
                }
                None => {
                    eprintln!("unknown code `{code}`");
                    exit(2);
                }
            }
            return;
        }
        "mcp" if !front::rust_cli() => exit(kei_cli_or_fail(&["mcp", "--kei-version", env!("CARGO_PKG_VERSION")], &[])),
        "mcp" => exit(mcp::serve()),
        "lsp" if !front::rust_cli() => exit(kei_cli_or_fail(&["lsp", "--kei-version", env!("CARGO_PKG_VERSION")], &[])),
        "lsp" => {
            let code = lsp::serve();
            verify::shutdown_workers();
            exit(code);
        }
        "spec" if !front::rust_cli() => exit(kei_cli_or_fail(&["spec"], &args[1..])),
        "spec" => exit(spec::cmd(&args[1..])),
        "fmt" if !front::rust_cli() => exit(kei_cli_or_fail(&["fmt"], &args[1..])),
        "fmt" => exit(fmt::cmd(&args[1..])),
        "doc" if !front::rust_cli() => exit(kei_cli_or_fail(&["doc"], &args[1..])),
        "doc" => exit(doc::cmd(&args[1..])),
        "review" if !front::rust_cli() => exit(kei_cli_or_fail(&["review"], &args[1..])),
        "review" => exit(review::cmd(&args[1..])),
        "__outputs" if !front::rust_cli() => exit(kei_cli_or_fail(&["outputs"], &args[1..])),
        "__outputs" => exit(cmd_outputs(&args[1..])),
        "__vcs" => exit(cmd_vcs(&args[1..])),
        "__c" => exit(cmd_c(&args[1..])),
        "__seed" => exit(cmd_seed()),
        "__spec-record" => exit(cmd_compare("spec-record", &args[1..])),
        "__cache-keys" => exit(cmd_compare("cache-keys", &args[1..])),
        "__seeds" => exit(cmd_compare("seeds", &args[1..])),
        // the keifront executable (built on first use), for tests that run
        // kei with another KEI_HOME
        "__front" => match front::keifront() {
            Ok(p) => {
                println!("{}", p.display());
                exit(0)
            }
            Err(e) => {
                eprintln!("error[K0501]: {e}");
                exit(1)
            }
        },
        // `keifront` compares the certificates (roadmap R6d13)
        "cert" if args.get(1).map(|a| a == "--diff").unwrap_or(false) && !front::rust_cli() => {
            exit(kei_cli_or_fail(&["cert-diff"], &args[2..]))
        }
        "cert" if args.get(1).map(|a| a == "--diff").unwrap_or(false) => {
            // flags such as --json and --strict are accepted; the rest are the files
            let files: Vec<&String> = args[2..].iter().filter(|a| !a.starts_with("--")).collect();
            if files.len() != 2 {
                eprintln!("usage: kei cert --diff OLD.json NEW.json [--json]");
                exit(2);
            }
            exit(cert_diff(files[0], files[1], args.iter().any(|a| a == "--json")));
        }
        "new" | "get" | "mod" if !front::rust_cli() => {
            let all: Vec<&str> = args.iter().map(String::as_str).collect();
            match front::kei_cli_args(&all) {
                Ok(code) => exit(code),
                Err((mut d, files)) => {
                    emit(&mut d, &files, false, json!({}));
                    exit(1)
                }
            }
        }
        "new" => exit(cmd_new(args.get(1).map(|s| s.as_str()))),
        "get" => exit(cmd_get(&args[1..])),
        "mod" => exit(cmd_mod(&args[1..])),
        _ => {}
    }
    let mut path = None;
    let mut o = Opts::default();
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| {
                eprintln!("missing value for {a}");
                exit(2)
            })
        };
        match a {
            "--json" => o.json = true,
            "--timeout" => o.timeout = val().parse().unwrap_or(DEFAULT_TIMEOUT),
            "--strict" => o.strict = true,
            "--spec-check" => o.spec_check = true,
            "--no-replay" => o.no_replay = true,
            "--simulate" => o.simulate = true,
            "--no-suggest" => o.no_suggest = true,
            "--save-regressions" => o.save_regressions = true,
            "--dry-run" => o.dry_run = true,
            "--stability" => o.stability = val().parse().unwrap_or(5).clamp(1, 100),
            "-o" => o.out = Some(val()),
            "--no-verify" => o.no_verify = true,
            "--allow-tested" => o.allow_tested = true,
            "--target" => o.target = Some(val()),
            "--emit-c" => o.emit_c = true,
            "--cpu" => o.cpu = Some(val()),
            "-n" => o.n = val().parse().unwrap_or(1000),
            "--seed" => o.seed = val().parse().unwrap_or(42),
            "--depth" => o.depth = val().parse().unwrap_or(protocols::DEFAULT_DEPTH).clamp(1, 1000),
            "--max-states" => o.max_states = val().parse().unwrap_or(protocols::DEFAULT_MAX_STATES).max(1),
            "--sequences" => o.sequences = val().parse().unwrap_or(protocols::DEFAULT_SEQUENCES),
            "--steps" => o.steps = val().parse().unwrap_or(protocols::DEFAULT_STEPS).clamp(1, 100_000),
            _ if a.starts_with('-') => {
                eprintln!("unknown flag {a}\n\n{USAGE}");
                exit(2);
            }
            _ => path = Some(a.to_string()),
        }
        i += 1;
    }
    let path = path.unwrap_or_else(|| ".".to_string());
    if o.strict {
        let mut refused = vec![];
        if o.no_verify {
            refused.push("--no-verify");
        }
        if o.allow_tested {
            refused.push("--allow-tested");
        }
        if o.timeout > DEFAULT_TIMEOUT {
            refused.push("--timeout above the default");
        }
        // exploring or testing less than the defaults lowers what a passing
        // protocol or actor is known to satisfy (ADR 0054)
        if o.lowered_bounds() {
            refused.push("--depth, --max-states, --sequences or --steps below the default");
        }
        if !refused.is_empty() {
            let mut d = [Diag::error("K0601", Default::default(), format!("strict mode refuses {}", refused.join(", ")))
                .with_hint("prove the code instead; escape hatches lower the guarantee and are not accepted under --strict")];
            emit(&mut d, &[], o.json, json!({"ok": false}));
            exit(1);
        }
    }
    // `dir/...` runs check/verify/test/cert on every package under dir (like Go).
    if let Some(root) = path.strip_suffix("/...").or(if path == "..." { Some(".") } else { None }) {
        if !matches!(cmd, "check" | "verify" | "test" | "cert") {
            eprintln!("`{cmd}` takes a single package, not `{path}`");
            exit(2);
        }
        let pkgs = package_dirs(Path::new(if root.is_empty() { "." } else { root }));
        if pkgs.is_empty() {
            eprintln!("no packages under {root}");
            exit(1);
        }
        if cmd == "verify" && verify_in_front(&o) {
            let paths: Vec<String> = pkgs.iter().map(|p| p.display().to_string()).collect();
            exit(verify_by_front(&paths, true, &o));
        }
        if cmd == "verify" && o.stability == 0 && !o.spec_check && pkgs.len() > 1 {
            let code = cmd_verify_many(&pkgs, &o);
            verify::shutdown_workers();
            exit(code);
        }
        let mut code = 0;
        for p in pkgs {
            let p = p.display().to_string();
            if !o.json {
                eprintln!("== {p}");
            }
            let c = match cmd {
                "check" => cmd_check(&p, &o),
                "verify" => cmd_verify(&p, &o),
                "test" => cmd_test(&p, &o),
                _ => cmd_cert(&p, &o),
            };
            code = code.max(c);
        }
        verify::shutdown_workers();
        exit(code);
    }
    let code = match cmd {
        "check" => cmd_check(&path, &o),
        "verify" => cmd_verify(&path, &o),
        "test" if o.simulate => cmd_simulate(&path, &o),
        "test" => cmd_test(&path, &o),
        "build" => cmd_build(&path, &o, false),
        "run" => cmd_build(&path, &o, true),
        "cert" => cmd_cert(&path, &o),
        "fix" => cmd_fix(&path, &o),
        "spec-lock" => cmd_spec_lock(&path, &o),
        "export-lean" => cmd_export_lean(&path, &o),
        "__verify-rest" => cmd_verify_rest(&path, &o),
        "check-protocol" => cmd_check_protocol(&path, &o),
        _ => {
            eprintln!("unknown command `{cmd}`\n\n{USAGE}");
            2
        }
    };
    verify::shutdown_workers();
    exit(code);
}

/// Directories under `root` that contain `.kei` files, skipping hidden
/// directories and nested modules.
fn package_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    fn walk(d: &Path, top: bool, out: &mut Vec<PathBuf>) {
        if !top && d.join("kei.mod").exists() {
            return;
        }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut es: Vec<_> = rd.flatten().collect();
        es.sort_by_key(|e| e.file_name());
        if es.iter().any(|e| e.path().extension().is_some_and(|x| x == "kei") && e.path().is_file()) {
            out.push(d.to_path_buf());
        }
        for e in es {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && !n.starts_with('.') && n != "target" {
                walk(&e.path(), false, out);
            }
        }
    }
    walk(root, true, &mut out);
    out
}

struct Ctx {
    prog: Program,
    files: Vec<String>,
}

impl Ctx {
    /// The program as loaded from `path`, for the verifier.
    fn source<'a>(&'a self, path: &'a str) -> verify::Source<'a> {
        verify::Source { path, prog: &self.prog, files: &self.files }
    }
}

pub(crate) fn emit(diags: &mut [Diag], files: &[String], json: bool, extra: serde_json::Value) {
    let mut sources: HashMap<String, Option<String>> = HashMap::new();
    for d in diags.iter_mut() {
        d.file = files.get(d.file_id as usize).cloned().unwrap_or_default();
        if d.file.is_empty() || d.line == 0 {
            continue;
        }
        let src = sources.entry(d.file.clone()).or_insert_with(|| std::fs::read_to_string(&d.file).ok());
        if let Some(src) = src {
            d.source_line = src.lines().nth(d.line as usize - 1).map(str::to_string);
            if d.fix.is_none() && d.severity == "error" {
                d.fix = fixes::suggest(d, src);
            }
        }
    }
    if json {
        let mut v = json!({ "diagnostics": diags });
        if let (Some(m), Some(e)) = (v.as_object_mut(), extra.as_object()) {
            for (k, x) in e {
                m.insert(k.clone(), x.clone());
            }
        }
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for d in diags.iter() {
            eprintln!("{}", d.render());
        }
    }
}

/// Load packages and type-check. Prints diagnostics on failure.
type FrontResult = Result<Ctx, (Vec<Diag>, Vec<String>)>;

fn front_raw(path: &str) -> FrontResult {
    match front::load_checked(path) {
        Ok((prog, files)) => {
            // frozen contracts (roadmap X5): any difference stops every command
            let d = speclock::check(path, &prog, &files);
            if !d.is_empty() {
                return Err((d, files));
            }
            Ok(Ctx { prog, files })
        }
        Err(e) => Err(e),
    }
}

fn front(path: &str, o: &Opts) -> Result<Ctx, i32> {
    match front_raw(path) {
        Ok(c) => Ok(c),
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            Err(1)
        }
    }
}

/// `kei __spec-record [--kei] PATH`: the record `kei spec-lock` would
/// write, on standard output, without writing it; with --kei, as keifront
/// makes it (roadmap R6d; the two were compared until R6e3).
/// `kei __spec-record` and `kei __cache-keys`: what the Rust code and, with
/// `--kei`, compiler/cli make of a program (compared until roadmap R6e3).
fn cmd_compare(what: &str, args: &[String]) -> i32 {
    let kei = args.iter().any(|a| a == "--kei");
    // `__seeds --seed S`
    let seed: u64 = args.iter().position(|a| a == "--seed").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(0);
    let Some(path) = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i - 1] != "--seed")).map(|x| x.1)
    else {
        eprintln!("usage: kei __{what} [--kei] PATH");
        return 2;
    };
    if kei {
        let seed_s = seed.to_string();
        let args: Vec<&str> = if what == "seeds" { vec![what, "--seed", &seed_s] } else { vec![what] };
        return match front::kei_cli(&args, path) {
            Ok(code) => code,
            Err((mut d, files)) => {
                emit(&mut d, &files, false, json!({}));
                1
            }
        };
    }
    match front::load_checked(path) {
        Ok((prog, files)) => {
            if what == "spec-record" {
                print!("{}", speclock::record(&prog, &files));
            } else if what == "seeds" {
                // the solver's seeds of `run_tests`
                let prog = codegen::with_extern_tests(&prog);
                let mut seeds = HashMap::new();
                for f in codegen::testable(&prog) {
                    let n = f.params.len();
                    if n > 0 {
                        seeds.insert(names::c_ident(&f.name), verify::smt_seeds(&prog, f, &seed_targets(n, seed)));
                    }
                }
                print!("{}", seeds_text(&seeds));
            } else {
                print!("{}", vcache::keys_text(&prog));
            }
            0
        }
        Err((mut d, files)) => {
            emit(&mut d, &files, false, json!({}));
            1
        }
    }
}

fn cmd_check(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() {
        let args: &[&str] = if o.json { &["check", "--json"] } else { &["check"] };
        return match front::kei_cli(args, path) {
            Ok(code) => code,
            Err((mut d, files)) => {
                emit(&mut d, &files, o.json, json!({"ok": false}));
                1
            }
        };
    }
    match front(path, o) {
        Ok(c) => {
            if o.json {
                emit(&mut [], &c.files, true, json!({"ok": true}));
            } else {
                eprintln!("{path}: ok");
            }
            0
        }
        Err(c) => c,
    }
}

/// Every function is proved, and the solver ran (a missing solver must never
/// count as "proved": `kei build` would erase the runtime checks).
fn functions_proved(out: &verify::Outcome) -> bool {
    !out.diags.iter().any(|d| d.code == "K0303")
        && out.reports.iter().filter(|r| r.kind != "property").all(|r| r.status == verify::Status::Proved)
}

/// `kei verify --stability N` (roadmap V1): prove every function N times
/// with different Z3 seeds and fact orders, without the cache, and report the
/// functions whose result changes between runs.
fn cmd_stability(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() && verify::kei_verifier() {
        let mut args = vec!["stability".to_string(), "--runs".into(), o.stability.to_string()];
        if o.json {
            args.push("--json".into());
        }
        return check_in_front(args, path, o, false);
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    // name -> (kind, proved runs, min seconds, max seconds), in program order
    let mut order: Vec<String> = Vec::new();
    let mut stats: HashMap<String, (&'static str, u64, f64, f64)> = HashMap::new();
    let mut solver_missing = false;
    for run in 1..=o.stability {
        let (out, times) = verify::verify_perturbed(&c.source(path), o.timeout, run);
        solver_missing |= out.diags.iter().any(|d| d.code == "K0303");
        let times: HashMap<String, f64> = times.into_iter().collect();
        for r in &out.reports {
            let t = times.get(&r.name).copied().unwrap_or(0.0);
            let e = stats.entry(r.name.clone()).or_insert_with(|| {
                order.push(r.name.clone());
                (r.kind, 0, f64::MAX, 0.0)
            });
            if r.status == verify::Status::Proved {
                e.1 += 1;
            }
            e.2 = e.2.min(t);
            e.3 = e.3.max(t);
        }
    }
    if solver_missing {
        eprintln!("error[K0303]: z3 could not be run; install z3 (e.g. `pip install z3-solver`) or set KEI_Z3");
        return 1;
    }
    let n = o.stability;
    let status = |proved: u64| {
        if proved == n {
            "stable"
        } else if proved == 0 {
            "failed"
        } else {
            "unstable"
        }
    };
    let mut ok = true;
    let mut rows = Vec::new();
    for name in &order {
        let (kind, proved, lo, hi) = stats[name];
        let st = status(proved);
        // a property that is never proved is reported by `kei verify`, not here
        if st == "unstable" || (st == "failed" && kind != "property") {
            ok = false;
        }
        rows.push(json!({
            "name": name, "kind": kind, "status": st, "proved_runs": proved, "runs": n,
            "min_seconds": (lo * 1000.0).round() / 1000.0, "max_seconds": (hi * 1000.0).round() / 1000.0,
        }));
    }
    if o.json {
        println!("{}", json!({ "runs": n, "timeout_ms": o.timeout, "functions": rows, "ok": ok }));
    } else {
        for name in &order {
            let (kind, proved, lo, hi) = stats[name];
            let st = status(proved);
            if st != "stable" {
                eprintln!("  {:8} {kind} `{name}`: proved in {proved} of {n} runs ({lo:.2}s to {hi:.2}s)", st.to_uppercase());
            }
        }
        let mut slow: Vec<(&String, f64)> = order.iter().map(|k| (k, stats[k].3)).collect();
        slow.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (name, hi) in slow.iter().take(3).filter(|x| x.1 >= 0.5) {
            eprintln!("  slowest  `{name}`: up to {hi:.2}s of solver time");
        }
        let unstable = order.iter().filter(|k| status(stats[*k].1) == "unstable").count();
        eprintln!(
            "{} functions, {n} runs each (timeout {} ms): {}",
            order.len(),
            o.timeout,
            if ok { "every result was the same in every run".to_string() } else { format!("{unstable} unstable") }
        );
    }
    if ok {
        0
    } else {
        1
    }
}

/// `kei verify --stability` and `--spec-check` in keifront (ADR 0071,
/// roadmap R6d11): `args` and the time limit, the cores and, with `salted`,
/// the cache's salt.
fn check_in_front(mut args: Vec<String>, path: &str, o: &Opts, salted: bool) -> i32 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    args.extend(["--timeout".to_string(), o.timeout.to_string(), "--jobs".into(), cores.to_string()]);
    if salted {
        if let Some(fp) = vcache::verifier_fingerprint() {
            args.extend(["--salt".to_string(), env!("CARGO_PKG_VERSION").to_string(), fp.to_string()]);
        }
    }
    args.push(path.into());
    let all: Vec<&str> = args.iter().map(String::as_str).collect();
    match front::kei_cli_args(&all) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

/// Solver timeout for the spec-check probes: a mutant that runs long is
/// inconclusive rather than worth the full budget.
fn probe_timeout(o: &Opts) -> u64 {
    o.timeout.min(2000)
}

/// `kei verify --spec-check` (roadmap V3): look for contracts that prove less
/// than they appear to. Mutants are made only of functions that are proved,
/// since a failing function would "kill" every mutant.
fn cmd_spec_check(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() && verify::kei_verifier() {
        let mut args = vec!["spec-check".to_string()];
        if o.json {
            args.push("--json".into());
        }
        return check_in_front(args, path, o, true);
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let out = verify::verify(&c.source(path), o.timeout);
    if out.diags.iter().any(|d| d.code == "K0303") {
        eprintln!("error[K0303]: z3 could not be run; install z3 (e.g. `pip install z3-solver`) or set KEI_Z3");
        return 1;
    }
    let proved: std::collections::HashSet<String> =
        out.reports.iter().filter(|r| r.status == verify::Status::Proved).map(|r| r.name.clone()).collect();
    let (reports, solver_missing) = specq::check(path, &c.prog, probe_timeout(o), &proved);
    let mut diags = specq::diags(&reports);
    let unproved: Vec<&str> = specq::targets(&c.prog).iter().filter(|f| !proved.contains(&f.name)).map(|f| f.name.as_str()).collect();
    let ok = !solver_missing && !reports.iter().any(|r| r.vacuous == Some(true));
    emit(&mut diags, &c.files, o.json, json!({ "functions": reports, "not_proved": unproved, "ok": ok }));
    if !o.json {
        for r in reports.iter().filter(|r| r.vacuous.is_some() || !r.trivial_ensures.is_empty() || !r.mutants.is_empty()) {
            let strength = r.spec_strength.map(|s| format!("{:.0}%", s * 100.0)).unwrap_or_else(|| "-".into());
            eprintln!(
                "  {:<9} `{}`: {} trivial ensures, mutants {} killed / {} survived / {} rejected by safety checks / {} inconclusive",
                if r.vacuous == Some(true) { "VACUOUS".to_string() } else { strength },
                r.name,
                r.trivial_ensures.len(),
                r.count("killed"),
                r.count("survived"),
                r.count("rejected"),
                r.count("inconclusive")
            );
        }
        for n in &unproved {
            eprintln!("  note: `{n}` is not proved, so its body was not mutated (run `kei verify` first)");
        }
        eprintln!("{}", if ok { "spec check done" } else { "spec check failed" });
    }
    if ok {
        0
    } else {
        1
    }
}

/// The errors of loading and checking `path`, with files and fixes filled in.
fn check_errors(path: &str) -> Vec<Diag> {
    match front::load_checked(path) {
        // frozen contracts (roadmap X5) are errors that no fix may remove
        Ok((prog, files)) => {
            let mut ds = speclock::check(path, &prog, &files);
            for d in ds.iter_mut() {
                d.file = files.get(d.file_id as usize).cloned().unwrap_or_default();
            }
            ds
        }
        Err((mut ds, files)) => {
            let mut srcs: HashMap<String, String> = HashMap::new();
            for d in ds.iter_mut() {
                d.file = files.get(d.file_id as usize).cloned().unwrap_or_default();
                let src = srcs.entry(d.file.clone()).or_insert_with(|| std::fs::read_to_string(&d.file).unwrap_or_default());
                if d.severity == "error" && d.line > 0 {
                    d.fix = fixes::suggest(d, src);
                }
            }
            ds.retain(|d| d.severity == "error");
            ds
        }
    }
}

/// `kei spec-lock`: in keifront (ADR 0071, roadmap R6d9); here with
/// `KEI_RUST_CLI=1`.
fn cmd_spec_lock(path: &str, o: &Opts) -> i32 {
    if front::rust_cli() {
        return speclock::cmd(path, o);
    }
    let args: &[&str] = if o.json { &["spec-lock", "--json"] } else { &["spec-lock"] };
    kei_command(args, path, o)
}

/// Run a command in keifront: its exit status, or the failure to start
/// keifront reported as a diagnostic.
/// Run `keifront --cli FIRST... REST...` for a command that takes its
/// arguments as they are.
fn kei_cli_or_fail(first: &[&str], rest: &[String]) -> i32 {
    let mut all: Vec<&str> = first.to_vec();
    all.extend(rest.iter().map(|a| a.as_str()));
    match front::kei_cli_args(&all) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, false, json!({"ok": false}));
            1
        }
    }
}

fn kei_command(args: &[&str], path: &str, o: &Opts) -> i32 {
    match front::kei_cli(args, path) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

/// `kei fix` (roadmap D2; in keifront since R6d9, here with `KEI_RUST_CLI=1`):
/// apply the suggested fixes one at a time, keeping
/// a fix only when the diagnostic it was made for goes away (the same error
/// no longer appears at or before that place), until no fix is left.
/// Proof failures get no automatic fix: changing a contract or the code to
/// make a proof pass is a decision, not a repair.
fn cmd_fix(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() {
        let mut args = vec!["fix"];
        if o.json {
            args.push("--json");
        }
        if o.dry_run {
            args.push("--dry-run");
        }
        return kei_command(&args, path, o);
    }
    let key = |d: &Diag| (d.code, d.message.clone());
    let pos = |d: &Diag| (d.file.clone(), d.line, d.col);
    let mut applied: Vec<serde_json::Value> = Vec::new();
    let mut tried: Vec<(String, u32, u32, String)> = Vec::new();
    if o.dry_run {
        let ds = check_errors(path);
        let fixes: Vec<serde_json::Value> = ds
            .iter()
            .filter_map(|d| d.fix.as_ref().map(|f| json!({"file": d.file, "line": d.line, "col": d.col, "code": d.code, "fix": f})))
            .collect();
        if o.json {
            println!("{}", serde_json::to_string_pretty(&json!({"fixes": fixes, "errors": ds.len()})).unwrap());
        } else {
            for f in &fixes {
                eprintln!(
                    "{}:{}:{}: [{}] {}",
                    f["file"].as_str().unwrap_or(""),
                    f["line"],
                    f["col"],
                    f["code"].as_str().unwrap_or(""),
                    f["fix"]["description"].as_str().unwrap_or("")
                );
            }
            eprintln!("{} fix(es) for {} error(s); run without --dry-run to apply", fixes.len(), ds.len());
        }
        return 0;
    }
    for _round in 0..50 {
        let ds = check_errors(path);
        let Some(d) = ds.iter().find(|d| d.fix.is_some() && !tried.contains(&(d.file.clone(), d.line, d.col, d.message.clone()))) else {
            break;
        };
        tried.push((d.file.clone(), d.line, d.col, d.message.clone()));
        let f = d.fix.clone().unwrap();
        let Ok(src) = std::fs::read_to_string(&d.file) else { continue };
        let Some(new) = fixes::apply(&src, &f.edits) else { continue };
        if std::fs::write(&d.file, &new).is_err() {
            continue;
        }
        let after = check_errors(path);
        // the same error at the same place (or earlier) means the fix did not work
        let same_before = ds.iter().filter(|x| key(x) == key(d)).count();
        let same_after: Vec<&Diag> = after.iter().filter(|x| key(x) == key(d)).collect();
        let gone = same_after.len() < same_before || same_after.iter().all(|x| pos(x) > pos(d));
        if !gone {
            let _ = std::fs::write(&d.file, &src);
            continue;
        }
        applied.push(json!({"file": d.file, "line": d.line, "col": d.col, "code": d.code, "description": f.description}));
        tried.clear();
        if !o.json {
            eprintln!("fixed {}:{}:{}: {}", d.file, d.line, d.col, f.description);
        }
    }
    let mut rest = check_errors(path);
    let ok = rest.is_empty();
    if o.json {
        println!("{}", serde_json::to_string_pretty(&json!({"applied": applied, "diagnostics": rest, "ok": ok})).unwrap());
    } else {
        for d in rest.iter_mut() {
            if let Ok(src) = std::fs::read_to_string(&d.file) {
                d.source_line = src.lines().nth(d.line.saturating_sub(1) as usize).map(str::to_string);
            }
            eprintln!("{}", d.render());
        }
        eprintln!(
            "{} fix(es) applied; {}",
            applied.len(),
            if ok { "the program checks".to_string() } else { format!("{} error(s) remain", rest.len()) }
        );
    }
    if ok {
        0
    } else {
        1
    }
}

fn cmd_verify_many(pkgs: &[PathBuf], o: &Opts) -> i32 {
    let trace = std::env::var("KEI_TRACE").is_ok();
    let t0 = std::time::Instant::now();
    // Ensure keifront is built once before loading packages in parallel.
    let _ = front::keifront();
    let paths: Vec<String> = pkgs.iter().map(|p| p.display().to_string()).collect();
    let loaded: Vec<std::sync::Mutex<Option<FrontResult>>> = paths.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(paths.len());
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= paths.len() {
                    break;
                }
                *loaded[i].lock().unwrap() = Some(front_raw(&paths[i]));
            });
        }
    });
    let loaded: Vec<FrontResult> = loaded.into_iter().map(|m| m.into_inner().unwrap().expect("package loaded")).collect();
    let t1 = std::time::Instant::now();

    let mut ok_indices = Vec::new();
    let mut ok_srcs = Vec::new();
    for (i, r) in loaded.iter().enumerate() {
        if let Ok(c) = r {
            ok_indices.push(i);
            ok_srcs.push(c.source(&paths[i]));
        }
    }
    let outcomes = verify::verify_many(&ok_srcs, o.timeout);
    let mut out_slots: Vec<Option<verify::Outcome>> = (0..paths.len()).map(|_| None).collect();
    for (i, out) in ok_indices.into_iter().zip(outcomes) {
        out_slots[i] = Some(out);
    }
    let t2 = std::time::Instant::now();
    if trace {
        eprintln!("trace cmd_verify_many ({} pkgs): front {:?}, verify {:?}, total {:?}", paths.len(), t1 - t0, t2 - t1, t2 - t0);
    }

    let mut code = 0;
    for ((path, res), out_opt) in paths.iter().zip(loaded).zip(out_slots) {
        if !o.json {
            eprintln!("== {path}");
        }
        let c = match res {
            Ok(c) => finish_verify(path, &c, out_opt.expect("outcome"), o),
            Err((mut d, files)) => {
                emit(&mut d, &files, o.json, json!({"ok": false}));
                1
            }
        };
        code = code.max(c);
    }
    code
}

/// Whether `kei verify` runs in keifront (`keifront --cli verify`, roadmap
/// R6d4): unless the Rust commands or the Rust verifier are asked for, or
/// the run is a stability or specification check.
fn verify_in_front(o: &Opts) -> bool {
    !front::rust_cli() && verify::kei_verifier() && o.stability == 0 && !o.spec_check
}

/// `kei verify` in keifront: it reads and proves the packages and reports
/// those whose functions are all proved; it hands the others, with their
/// verdicts, to `kei __verify-rest`.
fn verify_by_front(paths: &[String], many: bool, o: &Opts) -> i32 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut args: Vec<String> = vec!["verify".into(), "--timeout".into(), o.timeout.to_string(), "--jobs".into(), cores.to_string()];
    // the tests that replay counterexamples
    args.extend(["-n".to_string(), o.n.to_string(), "--seed".to_string(), o.seed.to_string()]);
    if let Some(fp) = vcache::verifier_fingerprint() {
        args.extend(["--salt".to_string(), env!("CARGO_PKG_VERSION").to_string(), fp.to_string()]);
    }
    for (on, flag) in [
        (many, "--many"),
        (o.json, "--json"),
        (o.strict, "--strict"),
        (o.no_replay, "--no-replay"),
        (o.no_suggest, "--no-suggest"),
        (o.save_regressions, "--save-regressions"),
    ] {
        if on {
            args.push(flag.into());
        }
    }
    args.extend(paths.iter().cloned());
    let all: Vec<&str> = args.iter().map(String::as_str).collect();
    match front::kei_cli_args(&all) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

/// `kei __verify-rest [FLAGS] PATH`, with the verdicts of keifront on
/// standard input: the rest of `kei verify` for a package that has
/// something to explain (counterexamples to run, invariants to suggest,
/// Lean proofs); a function without a verdict is proved here.
fn cmd_verify_rest(path: &str, o: &Opts) -> i32 {
    let mut verdicts = String::new();
    if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut verdicts) {
        eprintln!("error[K0501]: cannot read the verdicts: {e}");
        return 1;
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let out = verify::verify_answered(&c.source(path), &verdicts, o.timeout);
    finish_verify(path, &c, out, o)
}

fn cmd_verify(path: &str, o: &Opts) -> i32 {
    if verify_in_front(o) {
        return verify_by_front(&[path.to_string()], false, o);
    }
    if o.stability > 0 {
        return cmd_stability(path, o);
    }
    if o.spec_check {
        return cmd_spec_check(path, o);
    }
    let trace = std::env::var("KEI_TRACE").is_ok();
    let t0 = std::time::Instant::now();
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let t1 = std::time::Instant::now();
    let out = verify::verify(&c.source(path), o.timeout);
    let t2 = std::time::Instant::now();
    if trace {
        eprintln!("trace cmd_verify {path}: front {:?}, verify {:?}, total {:?}", t1 - t0, t2 - t1, t2 - t0);
    }
    finish_verify(path, &c, out, o)
}

fn finish_verify(path: &str, c: &Ctx, mut out: verify::Outcome, o: &Opts) -> i32 {
    lean_discharge(path, &mut out);
    let mut ok = functions_proved(&out) && !out.diags.iter().any(|d| d.code == "K0303");
    if o.strict {
        for r in out.reports.iter().filter(|r| r.kind == "property" && r.status != verify::Status::Proved) {
            let span = c.prog.find_fn(&r.name).map(|f| f.span).unwrap_or_default();
            out.diags.push(
                Diag::error("K0602", span, format!("property `{}` is not proved (strict mode)", r.name))
                    .with_hint("strengthen the contracts it relies on so the property follows from them"),
            );
            ok = false;
        }
    }
    // functions with loops that failed get candidate invariants (roadmap X6),
    // filtered by the loop-head states of the same test run that replays
    // the counterexamples
    let suggest = if o.no_suggest { Vec::new() } else { infer::targets(&c.prog, &out.diags) };
    let (confirmed, traces) =
        if o.no_replay { (Vec::new(), Vec::new()) } else { replay_counterexamples(Some(path), &c.prog, &mut out.diags, o, &suggest) };
    suggest_invariants(&c.source(path), &mut out.diags, &suggest, &traces, o);
    let mut saved = serde_json::Value::Null;
    if o.save_regressions && !confirmed.is_empty() {
        match save_regressions(path, &confirmed) {
            Ok(f) => saved = json!(f.display().to_string()),
            Err(e) => out.diags.push(Diag::error("K0501", Default::default(), format!("could not save the regression inputs: {e}"))),
        }
    }
    let reports = out.reports.clone();
    let mut extra = json!({ "functions": reports, "ok": ok });
    if !saved.is_null() {
        extra["regressions_saved"] = saved.clone();
    }
    emit(&mut out.diags, &c.files, o.json, extra);
    if !o.json {
        if let Some(f) = saved.as_str() {
            eprintln!("saved {} confirmed failing input(s) to {f}; `kei test` runs them first", confirmed.len());
        }
    }
    if !o.json {
        for r in &reports {
            let mark = match (&r.status, r.kind) {
                (verify::Status::Proved, _) => "proved  ",
                (_, "property") => "unproven",
                (verify::Status::Failed, _) => "FAILED  ",
                (verify::Status::Unknown, _) => "UNKNOWN ",
            };
            let lean = if r.lean > 0 { format!(", {} in Lean", r.lean) } else { String::new() };
            eprintln!("  {mark} {} `{}` ({}/{} obligations{lean})", r.kind, r.name, r.proved, r.obligations);
        }
        if reports.iter().any(|r| r.kind == "property" && r.status != verify::Status::Proved) {
            eprintln!("note: unproven properties are not build errors; `kei test` checks them by property-based testing");
        }
        eprintln!("{}", if ok { "verification succeeded" } else { "verification failed" });
    }
    if ok {
        0
    } else {
        1
    }
}

/// Scratch directory for generated C and harness binaries, private to this
/// thread: the unit tests run in parallel inside one process, and two
/// programs with the same stem would overwrite each other's files.
pub(crate) fn work_dir() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local!(static SLOT: usize = NEXT.fetch_add(1, Ordering::Relaxed));
    let slot = SLOT.with(|s| *s);
    let name = if slot == 0 { format!("kei-{}", std::process::id()) } else { format!("kei-{}-{slot}", std::process::id()) };
    let d = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&d).ok();
    d
}

fn is_exec(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// A tool shipped with this `kei` in a release archive (roadmap D5, ADR
/// 0051): `libexec/kei/z3` and `libexec/kei/zig/zig` beside the `bin`
/// directory that holds the executable. Bundled tools come before those on
/// the PATH, so a release always runs the versions it was tested with.
pub(crate) fn bundled(tool: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let libexec = exe.parent()?.parent()?.join("libexec").join("kei");
    let name = if cfg!(windows) { format!("{tool}.exe") } else { tool.to_string() };
    let p = if tool == "zig" { libexec.join("zig").join(name) } else { libexec.join(name) };
    if is_exec(&p) {
        Some(p)
    } else {
        None
    }
}

fn which(cmd: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    for dir in std::env::split_paths(&paths) {
        if is_exec(&dir.join(cmd)) {
            return true;
        }
        #[cfg(windows)]
        if is_exec(&dir.join(format!("{cmd}.exe"))) {
            return true;
        }
    }
    false
}

/// The CPU that `kei build` generates code for when none is given: the
/// x86-64-v2 level on x86-64 (every x86-64 server CPU since about 2009) and
/// the architecture baseline elsewhere, so that a binary runs on the machine
/// it is copied to, not only on the one that built it (ADR 0012).
fn default_cpu() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64_v2"
    } else {
        "baseline"
    }
}

/// Compile C to a native executable. Prefers `zig cc` (static musl, easy
/// cross-compilation); falls back to `cc -static`. `cpu` (`native`, a CPU
/// model or a level such as `x86_64_v3`) overrides the portable default for
/// native builds.
pub(crate) fn compile_c(c_path: &Path, out: &Path, target: Option<&str>, cpu: Option<&str>, opt: &str) -> Result<(), String> {
    let mut cmd;
    if let Ok(cc) = std::env::var("KEI_CC") {
        let mut parts = cc.split_whitespace();
        cmd = Command::new(parts.next().unwrap());
        cmd.args(parts);
        if let Some(t) = target {
            cmd.arg("-target").arg(t);
        }
    } else if let Some(zig) = bundled("zig").or_else(|| which("zig").then(|| PathBuf::from("zig"))) {
        cmd = Command::new(zig);
        cmd.arg("cc");
        // Linux: fully static musl binaries. Elsewhere the native libc is used
        // (macOS has no static libc; Windows links statically by default).
        let native = if cfg!(target_os = "linux") { "native-native-musl" } else { "native" };
        cmd.arg("-target").arg(target.unwrap_or(native));
        // zig would tune a native build for this machine's CPU; an explicit
        // target already gets that architecture's baseline
        match (cpu, target) {
            (Some(c), _) => {
                cmd.arg(format!("-mcpu={c}"));
            }
            (None, None) => {
                cmd.arg(format!("-mcpu={}", default_cpu()));
            }
            (None, Some(_)) => {}
        }
    } else {
        if target.is_some() {
            return Err("--target requires zig (install with `pip install ziglang`)".into());
        }
        cmd = Command::new("cc");
        if cfg!(target_os = "linux") {
            cmd.arg("-static");
        }
    }
    let is_darwin = match target {
        Some(t) => t.contains("macos") || t.contains("darwin"),
        None => cfg!(target_os = "macos"),
    };
    let is_msvc = target.is_some_and(|t| t.contains("msvc"));
    // Windows needs its unwind tables: mingw's startup code registers an SEH
    // handler, which fails to assemble without them.
    let is_windows = match target {
        Some(t) => t.contains("windows"),
        None => cfg!(windows),
    };
    cmd.args(opt.split_whitespace()).arg("-std=gnu11").arg("-fwrapv").arg("-w");
    if !is_windows {
        cmd.arg("-fno-asynchronous-unwind-tables").arg("-fno-unwind-tables");
    }
    if is_darwin {
        cmd.arg("-Wl,-dead_strip");
    } else if !is_msvc {
        cmd.arg("-ffunction-sections").arg("-fdata-sections").arg("-Wl,--gc-sections");
    }
    cmd.arg("-o").arg(out).arg(c_path);
    let res = cmd.output().map_err(|e| format!("cannot run C compiler: {e}"))?;
    if !res.status.success() {
        return Err(String::from_utf8_lossy(&res.stderr).into_owned());
    }
    // On macOS, ld64 ignores `-s`; run `strip` on native stripped builds to
    // trim local symbols and shrink `__LINKEDIT`.
    if cfg!(target_os = "macos") && target.is_none() && opt.split_whitespace().any(|f| f == "-s") && which("strip") {
        let _ = Command::new("strip").arg(out).output();
    }
    Ok(())
}

/// Content-addressed `.c` path so `zig cc` can reuse its object cache when the
/// generated C is unchanged. Verifies exact content on hit.
fn write_temp_c(csrc: &str, stem: &str) -> PathBuf {
    let no_cache = std::env::var("KEI_NO_CACHE").map(|v| !v.is_empty() && v != "0").unwrap_or(false);
    if !no_cache {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(csrc.as_bytes());
        let mut hex = String::with_capacity(16);
        for b in digest.iter().take(8) {
            use std::fmt::Write;
            let _ = write!(hex, "{b:02x}");
        }
        let dir = modsys::kei_home().join("cache").join("cc");
        if std::fs::create_dir_all(&dir).is_ok() {
            let path = dir.join(format!("{hex}.c"));
            if path.exists() && std::fs::read_to_string(&path).is_ok_and(|s| s == csrc) {
                return path;
            }
            let tmp = dir.join(format!("{hex}.{}.tmp", std::process::id()));
            if std::fs::write(&tmp, csrc).is_ok() {
                if std::fs::rename(&tmp, &path).is_ok() {
                    return path;
                }
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
    let p = work_dir().join(format!("{stem}.c"));
    std::fs::write(&p, csrc).expect("write C");
    p
}

/// The program with every name turned into a C identifier.
pub(crate) fn c_program(prog: &Program) -> Program {
    names::map_program(prog, &|_, n| names::c_ident(n))
}

fn output_name(path: &str) -> String {
    let p = Path::new(path);
    let base = if p.is_dir() {
        std::fs::canonicalize(p).ok().and_then(|c| c.file_name().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "main".into())
    } else {
        p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "main".into())
    };
    base
}

/// The C source of `prog` (src/codegen.rs).
fn c_source(prog: &Program, mode: codegen::Mode) -> String {
    let mut prog = codegen::erase_ghosts(prog);
    names::rename_program(&mut prog, &mut |_, s| names::c_ident_in_place(s));
    let mut cg = codegen::Cg::new(&prog, mode);
    cg.set_prune_dead(true);
    cg.program();
    cg.c_main();
    cg.finish()
}

/// The C program of `kei build`: made by compiler/gen (roadmap R6a, ADR
/// 0070), or by src/codegen.rs with KEI_RUST_CODEGEN=1, and
/// when the Kei front end cannot run (with a note: the two wrote the same C
/// when they were last compared, roadmap R6e3).
fn build_c(path: &str, prog: &Program, mode: codegen::Mode) -> String {
    if front::rust_codegen() {
        return c_source(prog, mode);
    }
    match front::kei_c(path, mode == codegen::Mode::Trusted) {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            eprintln!("note: compiler/gen wrote no C; using the Rust code generator");
            c_source(prog, mode)
        }
        Err(e) => {
            eprintln!("note: compiler/gen failed ({e}); using the Rust code generator");
            c_source(prog, mode)
        }
    }
}

/// `kei __seed`: compiler/seed/keifront.c as it should be, the C that
/// keifront makes of its own embedded sources (roadmap R6c).
fn cmd_seed() -> i32 {
    let dir = std::env::temp_dir().join(format!("kei-seed-{}", std::process::id()));
    let src = dir.join("compiler");
    for (p, text) in front::SOURCES {
        let f = src.join(p);
        if std::fs::create_dir_all(f.parent().unwrap()).and_then(|()| std::fs::write(&f, text)).is_err() {
            eprintln!("kei __seed: cannot write {}", f.display());
            return 1;
        }
    }
    let c = front::kei_c(&src.join("keifront").display().to_string(), true);
    let _ = std::fs::remove_dir_all(&dir);
    match c {
        Ok(c) if !c.is_empty() => {
            print!("{}{c}", front::seed_header());
            0
        }
        Ok(_) => {
            eprintln!("kei __seed: no C");
            1
        }
        Err(e) => {
            eprintln!("kei __seed: {e}");
            1
        }
    }
}

/// `kei __c [--trusted | --simulate | --explore] [--kei] PATH`: the C
/// program that `kei build` makes from PATH, in checked mode (as with
/// `--no-verify`) or in trusted mode, the one `kei test --simulate` runs,
/// or the explorer of `kei check-protocol`, by
/// src/codegen.rs or with --kei by compiler/gen (roadmap R6;
/// the two were compared until R6e3).
fn cmd_c(args: &[String]) -> i32 {
    // `--harness`: the property-based test harness of `kei test` (roadmap
    // R6b), with 100 iterations and seed 7, and with `--seeds FILE` the
    // inputs to run first (`NAME V1 V2 ...` per line)
    let harness = args.first().map(String::as_str) == Some("--harness");
    let mut args = if harness { &args[1..] } else { args };
    let mut seeds_file = None;
    if harness && args.first().map(String::as_str) == Some("--seeds") && args.len() > 1 {
        seeds_file = Some(args[1].clone());
        args = &args[2..];
    }
    // `--trace NAME`, repeated: the functions whose loops print their states
    let mut trace = Vec::new();
    while harness && args.first().map(String::as_str) == Some("--trace") && args.len() > 1 {
        trace.push(args[1].clone());
        args = &args[2..];
    }
    let trusted = !harness && args.first().map(String::as_str) == Some("--trusted");
    let args = if trusted { &args[1..] } else { args };
    // `--simulate`: the program of `kei test --simulate`; `--explore`: the
    // protocol explorer of `kei check-protocol`
    let simulate = !harness && !trusted && args.first().map(String::as_str) == Some("--simulate");
    let args = if simulate { &args[1..] } else { args };
    let explore = !harness && !trusted && !simulate && args.first().map(String::as_str) == Some("--explore");
    let args = if explore { &args[1..] } else { args };
    let (kei, path) = match args {
        [k, p] if k == "--kei" => (true, p),
        [p] => (false, p),
        _ => {
            eprintln!("usage: kei __c [--trusted | --simulate | --explore | --harness [--seeds FILE] [--trace NAME]...] [--kei] PATH");
            return 2;
        }
    };
    let mode = if trusted { codegen::Mode::Trusted } else { codegen::Mode::Checked };
    let seeds = match &seeds_file {
        Some(f) => match std::fs::read_to_string(f) {
            Ok(t) => parse_seeds(&t),
            Err(e) => {
                eprintln!("kei __c: cannot read {f}: {e}");
                return 1;
            }
        },
        None => HashMap::new(),
    };
    let c = if harness && kei {
        front::kei_harness(path, 100, 7, seeds_file.as_deref().map(Path::new), &trace)
    } else if harness {
        front::load_checked(path)
            .map(|(prog, _)| harness_source(&codegen::with_extern_tests(&prog), &seeds, 100, 7, &trace))
            .map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
    } else if explore && kei {
        front::kei_explorer(path)
    } else if explore {
        front::load_checked(path)
            .map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
            .and_then(|(prog, _)| if prog.protocols.is_empty() { Err("no protocol".into()) } else { protocols::explorer_source(&prog) })
    } else if simulate && kei {
        front::kei_simulation(path)
    } else if simulate {
        front::load_checked(path)
            .map(|(prog, _)| simulation_source(&prog))
            .map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
    } else if kei {
        front::kei_c(path, trusted)
    } else {
        front::load_checked(path)
            .map(|(prog, _)| c_source(&prog, mode))
            .map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
    };
    match c {
        Ok(t) => {
            print!("{t}");
            0
        }
        Err(e) => {
            eprintln!("kei __c: {e}");
            1
        }
    }
}

/// `kei build` and `kei run`: in keifront (ADR 0071, roadmap R6d8); here
/// with `KEI_RUST_CLI=1`, `KEI_RUST_CODEGEN=1` or the Rust verifier.
fn cmd_build(path: &str, o: &Opts, run: bool) -> i32 {
    if front::rust_cli() || front::rust_codegen() || !verify::kei_verifier() {
        return cmd_build_rust(path, o, run);
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut args: Vec<String> = vec!["build".into(), "--timeout".into(), o.timeout.to_string(), "--jobs".into(), cores.to_string()];
    args.extend(["-n".to_string(), o.n.to_string(), "--seed".to_string(), o.seed.to_string()]);
    if let Some(fp) = vcache::verifier_fingerprint() {
        args.extend(["--salt".to_string(), env!("CARGO_PKG_VERSION").to_string(), fp.to_string()]);
    }
    for (flag, v) in [("-o", &o.out), ("--target", &o.target), ("--cpu", &o.cpu)] {
        if let Some(v) = v {
            args.extend([flag.to_string(), v.clone()]);
        }
    }
    for (on, flag) in
        [(run, "--run"), (o.json, "--json"), (o.no_verify, "--no-verify"), (o.allow_tested, "--allow-tested"), (o.emit_c, "--emit-c")]
    {
        if on {
            args.push(flag.into());
        }
    }
    args.push(path.into());
    let all: Vec<&str> = args.iter().map(String::as_str).collect();
    match front::kei_cli_args(&all) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

fn cmd_build_rust(path: &str, o: &Opts, run: bool) -> i32 {
    let trace = std::env::var("KEI_TRACE").is_ok();
    let t0 = std::time::Instant::now();
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let t1 = std::time::Instant::now();
    if c.prog.find_fn("main").is_none() {
        let mut d = [Diag::error("K0211", Default::default(), "no `main` function in the main package")];
        emit(&mut d, &c.files, o.json, json!({}));
        return 1;
    }
    let mut mode = codegen::Mode::Checked;
    if !o.no_verify {
        let mut out = verify::verify(&c.source(path), o.timeout);
        lean_discharge(path, &mut out);
        let proved = functions_proved(&out);
        if proved {
            mode = codegen::Mode::Trusted;
            let mut warn: Vec<Diag> = out.diags.drain(..).filter(|d| d.severity == "warning").collect();
            if !warn.is_empty() && !o.json {
                emit(&mut warn, &c.files, false, json!({}));
            }
        } else if o.allow_tested {
            let results = run_tests(Some(path), &c.prog, o, &load_regressions(path, &c.prog));
            let failed = match &results {
                // an extern's test that did not finish (timeout, too many
                // discards) says nothing about this program's code; a failure
                // does
                Ok(r) => {
                    r.iter().any(|x| x["status"] != "pass" && x["status"] != "weak" && (x["kind"] != "extern" || x["status"] == "fail"))
                }
                Err(_) => true,
            };
            if failed {
                emit(&mut out.diags, &c.files, o.json, json!({}));
                eprintln!("build refused: unproven functions also failed property-based tests");
                return 1;
            }
            if !o.json {
                eprintln!("note: some contracts are unproven; they passed property-based tests and remain checked at run time");
            }
        } else {
            emit(&mut out.diags, &c.files, o.json, json!({}));
            eprintln!("build refused: verification failed (use --allow-tested to accept test-only evidence, or --no-verify)");
            return 1;
        }
    }
    let t2 = std::time::Instant::now();
    let csrc = build_c(path, &c.prog, mode);
    let t3 = std::time::Instant::now();
    let stem = output_name(path);
    let out_path =
        PathBuf::from(o.out.clone().unwrap_or_else(|| if run { work_dir().join(&stem).display().to_string() } else { stem.clone() }));
    let c_len = csrc.len();
    let c_path = if o.emit_c {
        let p = PathBuf::from(format!("{}.c", out_path.display()));
        std::fs::write(&p, csrc).expect("write C");
        p
    } else {
        write_temp_c(&csrc, &stem)
    };
    let cpu = o.cpu.clone().or_else(|| std::env::var("KEI_CPU").ok().filter(|c| !c.is_empty()));
    if let Err(e) = compile_c(&c_path, &out_path, o.target.as_deref(), cpu.as_deref(), "-O2 -s") {
        let mut d = [Diag::error("K0501", Default::default(), format!("C compiler failed:\n{e}"))];
        emit(&mut d, &c.files, o.json, json!({}));
        return 1;
    }
    let t4 = std::time::Instant::now();
    if trace {
        eprintln!(
            "trace cmd_build {path}: front {:?}, verify {:?}, codegen {:?} ({} KB), cc {:?}, total {:?}",
            t1 - t0,
            t2 - t1,
            t3 - t2,
            c_len / 1024,
            t4 - t3,
            t4 - t0
        );
    }
    if !o.json && !run {
        let size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
        eprintln!(
            "built {} ({} bytes, {})",
            out_path.display(),
            size,
            if mode == codegen::Mode::Trusted { "fully verified: runtime checks erased" } else { "runtime checks enabled" }
        );
    }
    if run {
        let p =
            if out_path.is_absolute() || out_path.components().count() > 1 { out_path.clone() } else { PathBuf::from(".").join(&out_path) };
        let st = Command::new(&p).status().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
        if o.out.is_none() {
            std::fs::remove_file(&out_path).ok();
        }
        return st;
    }
    0
}

fn seed_targets(n: usize, seed: u64) -> Vec<Vec<i64>> {
    let mut x = seed ^ 0xD1B54A32D192ED03;
    let mut rnd = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut t = vec![vec![0; n], vec![1; n], vec![-1; n], vec![i64::MAX; n], vec![i64::MIN; n]];
    for _ in 0..5 {
        t.push((0..n).map(|_| (rnd() % 2001) as i64 - 1000).collect());
    }
    t
}

fn run_tests(
    path: Option<&str>,
    prog: &Program,
    o: &Opts,
    regressions: &HashMap<String, Vec<Vec<i64>>>,
) -> Result<Vec<serde_json::Value>, String> {
    let prog = &codegen::with_extern_tests(prog);
    let mut seeds = HashMap::new();
    for f in codegen::testable(prog) {
        let n = f.params.len();
        if n > 0 {
            // saved regressions run first (roadmap X2), then inputs from the solver
            let mut s = regressions.get(&f.name).cloned().unwrap_or_default();
            s.extend(verify::smt_seeds(prog, f, &seed_targets(n, o.seed)));
            seeds.insert(names::c_ident(&f.name), s);
        }
    }
    let mut res = run_harness(prog, &seeds, o.n, o.seed, &[], Run { path, ..Run::TESTS })?;
    for v in res.iter_mut() {
        if let Some(mut name) = v["fn"].as_str().map(str::to_string) {
            if v["kind"] == "extern" {
                name = format!("{name}{}", codegen::EXTERN_TEST);
            }
            let r = regressions.get(&name).map(|r| r.len()).unwrap_or(0);
            v["smt_seeds"] = json!(seeds.get(&names::c_ident(&name)).map(|s| s.len() - r).unwrap_or(0));
            if r > 0 {
                v["regressions"] = json!(r);
            }
        }
    }
    Ok(res)
}

/// Where the regression inputs of a package are kept (roadmap X2):
/// `kei.regressions.json` in a package directory, `NAME.regressions.json`
/// beside a single-file program `NAME.kei`.
fn regressions_file(path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.extension().is_some_and(|e| e == "kei") {
        p.with_extension("regressions.json")
    } else {
        p.join("kei.regressions.json")
    }
}

/// A scalar argument (`Int`, `Bool` or a refinement of them) can be written
/// into the harness as a seed.
fn scalar_params(prog: &Program, f: &ast::FnDecl) -> bool {
    f.params.iter().all(|p| matches!(prog.base(&p.ty), ast::TypeRef::Int | ast::TypeRef::Bool | ast::TypeRef::F64))
}

/// A scalar input as the harness takes it: an Int, a Bool as 0/1, or the
/// bits of an F64.
fn scalar_value(prog: &Program, ty: &ast::TypeRef, v: &serde_json::Value) -> Option<i64> {
    if prog.base(ty) == ast::TypeRef::F64 {
        let x: f64 = match v {
            serde_json::Value::Number(n) => n.as_f64()?,
            serde_json::Value::String(s) => s.parse().ok()?,
            _ => return None,
        };
        return x.is_finite().then(|| x.to_bits() as i64);
    }
    match v {
        serde_json::Value::Bool(b) => Some(*b as i64),
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => match s.as_str() {
            "true" => Some(1),
            "false" => Some(0),
            _ => s.parse().ok(),
        },
        _ => None,
    }
}

/// The saved regression inputs, per function, ordered as its parameters.
/// Cases for functions that no longer exist or whose parameters changed are
/// skipped.
fn load_regressions(path: &str, prog: &Program) -> HashMap<String, Vec<Vec<i64>>> {
    let mut out: HashMap<String, Vec<Vec<i64>>> = HashMap::new();
    let Ok(text) = std::fs::read_to_string(regressions_file(path)) else { return out };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return out };
    for case in v["cases"].as_array().into_iter().flatten() {
        let Some(f) = case["fn"].as_str().and_then(|n| prog.find_fn(n)) else { continue };
        if !scalar_params(prog, f) {
            continue;
        }
        let row: Option<Vec<i64>> = f.params.iter().map(|p| scalar_value(prog, &p.ty, &case["input"][&p.name])).collect();
        if let Some(row) = row {
            out.entry(f.name.clone()).or_default().push(row);
        }
    }
    out
}

/// Roadmap X2: a counterexample is a claim, not yet a bug. Run each function
/// that has one in checked mode, first on the counterexample's inputs and
/// then on generated inputs, and record on every `K0301` whether a run
/// really breaks the contract (`reproduced`) or not (`not_reproduced`: the
/// proof is missing a fact, often a loop invariant, which is not
/// necessarily a bug in the code).
/// Run the counterexamples of `diags` (roadmap X2) and test the functions
/// in `trace` while printing their loop-head states (roadmap X6): the
/// confirmed failing inputs, and the trace lines.
fn replay_counterexamples(
    path: Option<&str>,
    prog: &Program,
    diags: &mut [Diag],
    o: &Opts,
    trace: &[String],
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    // the harness tests the extern wrappers too: they are skipped below
    let prog = &codegen::with_extern_tests(prog);
    let fn_of = |d: &Diag| d.message.strip_prefix("in `").and_then(|m| m.split_once('`')).map(|x| x.0.to_string());
    let mut targets: Vec<String> = Vec::new();
    let mut seeds: HashMap<String, Vec<Vec<i64>>> = HashMap::new();
    // index of each diagnostic's own input among its function's seeds
    let mut seed_of: Vec<Option<usize>> = vec![None; diags.len()];
    for (i, d) in diags.iter().enumerate() {
        if d.code != "K0301" || d.severity != "error" {
            continue;
        }
        let Some(f) = fn_of(d).and_then(|n| prog.find_fn(&n)) else { continue };
        if !matches!(f.kind, FnKind::Function | FnKind::Example) || !codegen::testable(prog).iter().any(|t| t.name == f.name) {
            continue;
        }
        if !targets.contains(&f.name) {
            targets.push(f.name.clone());
        }
        if scalar_params(prog, f) && !f.params.is_empty() {
            let inputs = d.inputs.clone().unwrap_or_default();
            let row: Option<Vec<i64>> = f
                .params
                .iter()
                .map(|p| inputs.iter().find(|(n, _)| *n == p.name).and_then(|(_, v)| scalar_value(prog, &p.ty, &json!(v))))
                .collect();
            if let Some(row) = row {
                let s = seeds.entry(names::c_ident(&f.name)).or_default();
                seed_of[i] = Some(s.iter().position(|r| *r == row).unwrap_or_else(|| {
                    s.push(row);
                    s.len() - 1
                }));
            }
        }
    }
    let testable: Vec<String> = codegen::testable(prog).iter().map(|f| f.name.clone()).collect();
    let trace: Vec<String> = trace.iter().filter(|t| testable.contains(t)).cloned().collect();
    if targets.is_empty() && trace.is_empty() {
        return (Vec::new(), Vec::new());
    }
    // the loop-head states come from a harness of their own, built and run
    // beside the replay: printing them changes how the compiled loops run,
    // and must not change what the replay reports
    let (results, traces) = std::thread::scope(|sc| {
        let traced = (!trace.is_empty()).then(|| {
            let skip: Vec<String> = testable.iter().filter(|f| !trace.contains(f)).map(|f| names::c_ident(f)).collect();
            let n = o.n.min(300);
            let trace = &trace;
            sc.spawn(move || run_harness(prog, &HashMap::new(), n, o.seed, &skip, Run { name: "trace", replay: false, trace, path }))
        });
        let results = if targets.is_empty() {
            Ok(Vec::new())
        } else {
            let skip: Vec<String> = testable.iter().filter(|f| !targets.contains(f)).map(|f| names::c_ident(f)).collect();
            run_harness(prog, &seeds, o.n, o.seed, &skip, Run { replay: true, path, ..Run::TESTS })
        };
        let traces: Vec<serde_json::Value> = traced
            .and_then(|h| h.join().ok())
            .and_then(Result::ok)
            .map(|res| res.into_iter().filter(|v| v.get("loop_trace").is_some()).collect())
            .unwrap_or_default();
        (results, traces)
    });
    let mut confirmed = Vec::new();
    for (i, d) in diags.iter_mut().enumerate() {
        let Some(name) = fn_of(d).filter(|n| targets.contains(n)) else { continue };
        let replay = match &results {
            Err(e) => json!({"status": "not_run", "reason": e.lines().next().unwrap_or("the test harness could not be built"),
                "note": "the counterexample was not run: the test harness could not be built"}),
            Ok(res) => {
                let own = seed_of[i].and_then(|k| res.iter().find(|v| v["fn"] == name.as_str() && v["replay"].as_i64() == Some(k as i64)));
                let pbt = res.iter().find(|v| v["fn"] == name.as_str() && v.get("replay").is_none());
                let inputs = d.inputs.clone().unwrap_or_default();
                let shown = inputs.iter().map(|(k, v)| format!("{k} = {v}")).collect::<Vec<_>>().join(", ");
                match (own, pbt) {
                    (Some(r), _) if r["status"] == "fail" => {
                        let input: serde_json::Map<String, serde_json::Value> = inputs
                            .iter()
                            .map(|(k, v)| (k.clone(), v.parse::<i64>().map(|n| json!(n)).unwrap_or_else(|_| json!(v))))
                            .collect();
                        let input = serde_json::Value::Object(input);
                        if !confirmed.iter().any(|c: &serde_json::Value| c["fn"] == name.as_str() && c["input"] == input) {
                            confirmed.push(json!({"fn": name, "input": input, "message": r["message"], "line": r["line"]}));
                        }
                        json!({"status": "reproduced", "by": "counterexample", "input": input, "line": r["line"], "message": r["message"],
                            "note": format!("confirmed by running it: `{name}({shown})` fails at line {}: {}", r["line"], r["message"].as_str().unwrap_or(""))})
                    }
                    (_, Some(v)) if v["status"] == "fail" => {
                        if !confirmed.iter().any(|c: &serde_json::Value| c["fn"] == name.as_str() && c["input"] == v["input"]) {
                            confirmed.push(json!({"fn": name, "input": v["input"], "message": v["message"], "line": v["line"]}));
                        }
                        json!({"status": "reproduced", "by": "testing", "input": v["input"], "line": v["line"], "message": v["message"],
                            "counterexample_run": own.is_some(),
                            "note": format!("{}, but testing found `{name}({})` failing at line {}: {}",
                                if own.is_some() { "this counterexample did not fail when run" } else { "this counterexample could not be run" },
                                render_input(&v["input"]), v["line"], v["message"].as_str().unwrap_or(""))})
                    }
                    (_, Some(v)) if v["status"] == "timeout" => json!({"status": "not_run", "reason": "a test case ran too long",
                        "note": "the counterexample could not be confirmed: a test case ran too long"}),
                    (_, Some(v)) => json!({"status": "not_reproduced", "tests": v["tests"], "counterexample_run": own.is_some(),
                        "note": format!(
                            "not reproduced: {}{} generated inputs ran without breaking the contract; the proof may be missing a fact (often in a loop invariant) rather than the code being wrong",
                            if own.is_some() { "the counterexample and " } else { "" }, v["tests"])}),
                    (_, None) => json!({"status": "not_run", "reason": "no test result", "note": "the counterexample was not run"}),
                }
            }
        };
        let mut replay = replay;
        if prog.find_fn(&name).is_some_and(|f| f.kind == FnKind::Example) {
            // an example has no inputs: running it asks whether the code agrees with it
            let note = match replay["status"].as_str() {
                Some("reproduced") => {
                    Some(format!("running the example fails too, at line {}: {}", replay["line"], replay["message"].as_str().unwrap_or("")))
                }
                Some("not_reproduced") => {
                    Some("running the example passes: the code agrees with the example, and only the contracts do not say so".to_string())
                }
                _ => None,
            };
            if let Some(n) = note {
                replay["note"] = json!(n);
            }
        }
        d.replay = Some(replay);
    }
    (confirmed, traces)
}

/// Attach candidate loop invariants (roadmap X6) to the first error of each
/// function in `targets`, with a fix when they make the function verify.
fn suggest_invariants(src: &verify::Source, diags: &mut [Diag], targets: &[String], traces: &[serde_json::Value], o: &Opts) {
    if targets.is_empty() {
        return;
    }
    let t0 = std::time::Instant::now();
    let traces = infer::parse_traces(traces);
    if std::env::var("KEI_TRACE").is_ok() {
        eprintln!("trace infer: {} loop-head states read in {:?}", traces.len(), t0.elapsed());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let fn_of = |d: &Diag| d.message.strip_prefix("in `").and_then(|m| m.split_once('`')).map(|x| x.0.to_string());
    let failing = |d: &Diag| (d.code == "K0301" || d.code == "K0302") && d.severity == "error";
    for name in targets {
        let Some(f) = src.prog.find_fn(name) else { continue };
        let failures = diags.iter().filter(|d| failing(d) && fn_of(d).as_deref() == Some(name)).count();
        let Some(s) = infer::suggest(src, f, &traces, failures, o.timeout.min(1000), deadline) else { continue };
        let Some(d) = diags.iter_mut().find(|d| failing(d) && fn_of(d).as_deref() == Some(name)) else { continue };
        d.suggestion = Some(s.to_json());
        d.suggestion_text = Some(s.render(name));
        if s.proves {
            // the loops are in the function's file
            if let Some(text) = src.files.get(f.span.file as usize).and_then(|p| std::fs::read_to_string(p).ok()) {
                d.fix = s.fix(&text);
            }
        }
    }
}

/// The undecided obligations of `out` that can be stated in Lean (roadmap V6).
fn lean_obligations(diags: &[Diag]) -> Vec<lean::Obligation> {
    let mut obs: Vec<lean::Obligation> = Vec::new();
    for d in diags {
        let Some(l) = &d.lean else { continue };
        let (Some(name), Some(st)) = (l["name"].as_str(), l["statement"].as_str()) else { continue };
        if !obs.iter().any(|o| o.name == name) {
            let what = d.message.replace("could not decide", "").replace("  ", " ");
            obs.push(lean::Obligation { name: name.to_string(), statement: st.to_string(), what });
        }
    }
    // two statements under one name (a hash collision) prove neither
    let clash = |o: &lean::Obligation| {
        diags.iter().filter_map(|d| d.lean.as_ref()).any(|l| l["name"] == o.name.as_str() && l["statement"] != o.statement.as_str())
    };
    obs.retain(|o| !clash(o));
    obs
}

/// Accept the undecided obligations that the Lean project beside `path`
/// proves (roadmap V6): their errors go, and their functions count them as
/// proved in Lean. When the project cannot be checked, say so (`K0307`).
fn lean_discharge(path: &str, out: &mut verify::Outcome) {
    let obs = lean_obligations(&out.diags);
    let dir = lean::project_dir(path);
    if obs.is_empty() || !dir.join("Proofs.lean").exists() {
        return;
    }
    let checked = match lean::check(&dir, &obs) {
        Ok(c) => c,
        Err(e) => {
            let mut d = Diag::error("K0307", Default::default(), format!("the Lean proofs in {} could not be checked: {e}", dir.display()));
            if e.starts_with("cannot run") {
                d = d.with_hint(
                    "install Lean 4 (`lake` on the PATH, or KEI_LEAN pointing at the toolchain); until then the obligations stay undecided",
                );
            }
            out.diags.push(d);
            return;
        }
    };
    for (name, why) in &checked.rejected {
        out.diags.push(Diag::error(
            "K0307",
            Default::default(),
            format!("the Lean theorem `{name}` in {} was not accepted: {why}", dir.join("Proofs.lean").display()),
        ));
    }
    let accepted = checked.accepted;
    let fn_of = |d: &Diag| d.message.strip_prefix("in `").and_then(|m| m.split_once('`')).map(|x| x.0.to_string());
    let mut gained: HashMap<String, usize> = HashMap::new();
    out.diags.retain(|d| {
        let ok = d.lean.as_ref().and_then(|l| l["name"].as_str()).is_some_and(|n| accepted.iter().any(|a| a == n));
        if ok {
            *gained.entry(fn_of(d).unwrap_or_default()).or_default() += 1;
        }
        !ok
    });
    for r in out.reports.iter_mut() {
        let Some(n) = gained.get(&r.name) else { continue };
        r.proved += n;
        r.lean += n;
        let failing = out.diags.iter().any(|d| d.severity == "error" && fn_of(d).as_deref() == Some(r.name.as_str()));
        if !failing && r.proved == r.obligations {
            r.status = verify::Status::Proved;
        }
    }
}

/// `kei export-lean [path]` (roadmap V6): write the obligations the solver
/// cannot decide as Lean 4 statements, in a Lake project beside the package.
fn cmd_export_lean(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() && verify::kei_verifier() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut args: Vec<String> =
            vec!["export-lean".into(), "--timeout".into(), o.timeout.to_string(), "--jobs".into(), cores.to_string()];
        if let Some(fp) = vcache::verifier_fingerprint() {
            args.extend(["--salt".to_string(), env!("CARGO_PKG_VERSION").to_string(), fp.to_string()]);
        }
        args.push(path.into());
        let all: Vec<&str> = args.iter().map(String::as_str).collect();
        return match front::kei_cli_args(&all) {
            Ok(code) => code,
            Err((mut d, files)) => {
                emit(&mut d, &files, o.json, json!({"ok": false}));
                1
            }
        };
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let out = verify::verify(&c.source(path), o.timeout);
    let obs = lean_obligations(&out.diags);
    let dir = lean::project_dir(path);
    if obs.is_empty() {
        eprintln!("no undecided obligation can be stated in Lean (only `K0302` obligations over integers and booleans can)");
        return 0;
    }
    match lean::export(&dir, &obs) {
        Ok(lean::Exported { missing, mut stale }) => {
            eprintln!("wrote {} obligation(s) to {}", obs.len(), dir.join("KeiObligations.lean").display());
            stale.sort();
            stale.dedup();
            if !stale.is_empty() {
                eprintln!(
                    "{} proves statements that changed or are no longer needed; delete these theorems: {}",
                    dir.join("Proofs.lean").display(),
                    stale.join(", ")
                );
            }
            if missing.is_empty() {
                eprintln!(
                    "prove them in {}, then run `kei verify` (check the project with `lake build`)",
                    dir.join("Proofs.lean").display()
                );
            } else {
                eprintln!("{} lacks these theorems; add them:", dir.join("Proofs.lean").display());
                print!("{}", lean::stubs(&missing));
            }
            0
        }
        Err(e) => fail(format!("{}: {e}", dir.display())),
    }
}

/// `{"x": 1, "y": true}` as `x = 1, y = true`.
fn render_input(v: &serde_json::Value) -> String {
    match v.as_object() {
        Some(m) => m.iter().map(|(k, v)| format!("{k} = {v}")).collect::<Vec<_>>().join(", "),
        None => v.to_string(),
    }
}

/// `kei verify --save-regressions`: append the confirmed failing inputs
/// (shrunk) to the package's regression file, which `kei test` runs first.
fn save_regressions(path: &str, confirmed: &[serde_json::Value]) -> Result<PathBuf, String> {
    let file = regressions_file(path);
    let mut doc: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({"kei_regressions": 1, "cases": []}));
    if !doc["cases"].is_array() {
        doc["cases"] = json!([]);
    }
    let cases = doc["cases"].as_array_mut().unwrap();
    for c in confirmed {
        let case = json!({"fn": c["fn"], "input": c["input"], "message": c["message"]});
        if !cases.iter().any(|x| x["fn"] == case["fn"] && x["input"] == case["input"]) {
            cases.push(case);
        }
    }
    std::fs::write(&file, serde_json::to_string_pretty(&doc).unwrap() + "\n").map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(file)
}

/// How a test harness runs: its file name in the work directory, whether it
/// first replays the seeds on their own (`KEI_REPLAY`, roadmap X2), and the
/// functions whose loop heads print their variables (roadmap X6). With
/// `path`, the program's source, compiler/gen writes the harness from it
/// (roadmap R6b); without, src/codegen.rs from the program as given.
#[derive(Clone, Copy)]
struct Run<'a> {
    name: &'a str,
    replay: bool,
    trace: &'a [String],
    path: Option<&'a str>,
}

impl Run<'_> {
    const TESTS: Run<'static> = Run { name: "harness", replay: false, trace: &[], path: None };
}

/// Compile the test harness of `prog` into the work directory as `name`.
fn build_harness(prog: &Program, seeds: &HashMap<String, Vec<Vec<i64>>>, iterations: u64, seed: u64, run: Run) -> Result<PathBuf, String> {
    let Run { name, trace, path, .. } = run;
    let dir = work_dir();
    let c = match path {
        Some(path) => harness_c(path, prog, seeds, iterations, seed, trace, &dir.join(format!("{name}.seeds"))),
        None => harness_source(prog, seeds, iterations, seed, trace),
    };
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(name);
    std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
    compile_c(&c_path, &exe, None, None, "-O1")?;
    Ok(exe)
}

/// The C program of the property-based test harness of `prog` (its extern
/// test wrappers added): the functions in checked mode, then the
/// generators, printers, shrinkers and `main` of the harness.
fn harness_source(prog: &Program, seeds: &HashMap<String, Vec<Vec<i64>>>, iterations: u64, seed: u64, trace: &[String]) -> String {
    let cprog = c_program(&codegen::erase_ghosts(prog));
    let mut cg = codegen::Cg::new(&cprog, codegen::Mode::Checked);
    cg.trace = trace.to_vec();
    cg.program();
    let mut c = cg.finish();
    c.push_str(&codegen::harness(&cprog, seeds, iterations, seed));
    c
}

/// The C program of the property-based test harness of the program at
/// `path` (`prog`, its extern test wrappers added), by compiler/gen (roadmap
/// R6b, ADR 0070) with the seeds written to `seeds_file`, or by
/// src/codegen.rs as `build_c` chooses.
fn harness_c(
    path: &str,
    prog: &Program,
    seeds: &HashMap<String, Vec<Vec<i64>>>,
    iterations: u64,
    seed: u64,
    trace: &[String],
    seeds_file: &Path,
) -> String {
    if front::rust_codegen() {
        return harness_source(prog, seeds, iterations, seed, trace);
    }
    let c = std::fs::write(seeds_file, seeds_text(seeds))
        .map_err(|e| format!("cannot write {}: {e}", seeds_file.display()))
        .and_then(|()| front::kei_harness(path, iterations, seed, Some(seeds_file), trace));
    match c {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            eprintln!("note: compiler/gen wrote no test harness; using the Rust code generator");
            harness_source(prog, seeds, iterations, seed, trace)
        }
        Err(e) => {
            eprintln!("note: compiler/gen failed on the test harness ({e}); using the Rust code generator");
            harness_source(prog, seeds, iterations, seed, trace)
        }
    }
}

/// Seeds written one per line as `NAME V1 V2 ...` (see `seeds_text`).
fn parse_seeds(text: &str) -> HashMap<String, Vec<Vec<i64>>> {
    let mut out: HashMap<String, Vec<Vec<i64>>> = HashMap::new();
    for l in text.lines() {
        let mut w = l.split(' ').filter(|x| !x.is_empty());
        if let Some(name) = w.next() {
            out.entry(name.to_string()).or_default().push(w.map(|v| v.parse().unwrap_or(0)).collect());
        }
    }
    out
}

/// The seeds of the harness as compiler/gen reads them: a line `NAME V1 V2
/// ...` for each row, the functions in name order.
fn seeds_text(seeds: &HashMap<String, Vec<Vec<i64>>>) -> String {
    let mut names: Vec<&String> = seeds.keys().collect();
    names.sort();
    let mut o = String::new();
    for n in names {
        for r in &seeds[n] {
            o.push_str(n);
            for v in r {
                o.push_str(&format!(" {v}"));
            }
            o.push('\n');
        }
    }
    o
}

/// How many inputs `kei review` gives the old and the new body (roadmap X9).
pub(crate) const OUTPUT_INPUTS: u64 = 500;

/// `kei __vcs [--smt [--seed N] | --verdicts | --probes | --mutants] [--kei] PATH`: the verifier's
/// obligations before solving, in the form compiler/verify reproduces
/// (roadmap R2), or with `--smt` the solver scripts made from them (under
/// the perturbation of `--stability` run N with `--seed N`), with
/// `--verdicts` the verdict on each function, or with `--probes` and
/// `--mutants` the obligations of the spec check's contract probes and
/// mutants; with `--kei`, those of compiler/verify.
fn cmd_vcs(args: &[String]) -> i32 {
    let mode = match args.first().map(String::as_str) {
        Some("--smt") => "smt",
        Some("--verdicts") => "verdicts",
        Some("--probes") => "probes",
        Some("--mutants") => "mutants",
        _ => "vcs",
    };
    let mut args = if mode == "vcs" { args } else { &args[1..] };
    // `--smt --seed N`: the scripts of a run of `kei verify --stability`
    let mut seed = 0u64;
    if mode == "smt" && args.first().map(String::as_str) == Some("--seed") {
        seed = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        args = args.get(2..).unwrap_or(&[]);
    }
    let (kei, path) = match args {
        [k, p] if k == "--kei" => (true, p),
        [p] => (false, p),
        _ => {
            eprintln!("usage: kei __vcs [--smt [--seed N] | --verdicts | --probes | --mutants] [--kei] PATH");
            return 2;
        }
    };
    if kei {
        return match front::kei_vcs(path, mode, seed) {
            Ok(t) => {
                print!("{t}");
                0
            }
            Err(e) => {
                eprintln!("kei __vcs: {e}");
                1
            }
        };
    }
    match front::load_checked(path) {
        Ok((prog, files)) => {
            print!(
                "{}",
                match mode {
                    "smt" => verify::dump_smt(&prog, seed),
                    "verdicts" => verify::dump_verdicts(&prog, &files),
                    "probes" => verify::dump_probes(&prog),
                    "mutants" => verify::dump_mutants(&prog),
                    _ => verify::dump_vcs(&prog),
                }
            );
            0
        }
        Err(_) => {
            eprintln!("kei __vcs: {path} does not load");
            1
        }
    }
}

/// `kei __outputs PATH [--seeds FILE] NAME...`, which `kei review` runs in
/// the old and the new tree (roadmap X9): for each named function, one JSON
/// line per input with what the function returned (`out`), the message it
/// failed with (`fail`), or that it ran too long (`timeout`); inputs that
/// the precondition rejects are `discard`. The inputs are the arguments of
/// the calls in the program's examples (in the old tree, those of the new
/// one, read from FILE), then random ones from a fixed seed. The first line
/// gives the seeds used; a function that cannot be run gets a `not_run` line.
fn cmd_outputs(args: &[String]) -> i32 {
    let Some(path) = args.first() else {
        eprintln!("usage: kei __outputs PATH [--seeds FILE] NAME...");
        return 2;
    };
    let mut rest = &args[1..];
    let mut seed_file = None;
    if rest.first().map(String::as_str) == Some("--seeds") {
        seed_file = rest.get(1);
        rest = rest.get(2..).unwrap_or(&[]);
    }
    let Ok((prog, _)) = front::load_checked(path) else {
        println!("{}", json!({"error": "the package does not load"}));
        return 1;
    };
    let testable: Vec<&ast::FnDecl> = codegen::testable(&prog).into_iter().filter(|f| rest.contains(&f.name)).collect();
    let mut seeds: HashMap<String, Vec<Vec<i64>>> = match seed_file {
        Some(file) => match std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            Some(s) => s,
            None => {
                println!("{}", json!({"error": format!("cannot read the seeds in {file}")}));
                return 1;
            }
        },
        None => testable.iter().map(|f| (f.name.clone(), example_seeds(&prog, f))).collect(),
    };
    seeds.retain(|_, rows| !rows.is_empty());
    println!("{}", json!({ "seeds": seeds }));
    for n in rest.iter().filter(|n| !testable.iter().any(|f| &f.name == *n)) {
        println!("{}", json!({"fn": n, "not_run": "its inputs cannot be generated (a capability, channel or inout parameter)"}));
    }
    if testable.is_empty() {
        return 0;
    }
    // seeds of the old tree's function only when they fit its parameters
    let by_c: HashMap<String, Vec<Vec<i64>>> = testable
        .iter()
        .filter_map(|f| {
            let rows: Vec<Vec<i64>> = seeds.get(&f.name)?.iter().filter(|r| r.len() == f.params.len()).cloned().collect();
            Some((names::c_ident(&f.name), rows))
        })
        .collect();
    let exe = match build_harness(&prog, &by_c, OUTPUT_INPUTS, 1, Run { name: "outputs", path: Some(path), ..Run::TESTS }) {
        Ok(e) => e,
        Err(e) => {
            println!("{}", json!({"error": format!("the test harness does not build: {e}")}));
            return 1;
        }
    };
    let kei_names: HashMap<String, &str> = testable.iter().map(|f| (names::c_ident(&f.name), f.name.as_str())).collect();
    // a function that runs too long ends the harness (status 124) on its
    // `timeout` row; run it again for the functions that have no rows yet
    let mut todo: Vec<String> = testable.iter().map(|f| names::c_ident(&f.name)).collect();
    while !todo.is_empty() {
        let Ok(out) = Command::new(&exe).arg("--outputs").args(&todo).output() else { return 1 };
        let mut seen: Vec<String> = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let Some(c) = v["fn"].as_str().map(str::to_string) else { continue };
            if v.get("status").is_some() {
                // the timeout of a precondition: no row to attach it to
                v = json!({"fn": c, "not_run": "its precondition ran too long"});
            }
            if let Some(n) = kei_names.get(&c) {
                v["fn"] = json!(n);
            }
            if !seen.contains(&c) {
                seen.push(c);
            }
            println!("{v}");
        }
        match out.status.code() {
            Some(0) => break,
            Some(124) if !seen.is_empty() => todo.retain(|c| !seen.contains(c)),
            _ => {
                println!("{}", json!({"error": format!("the test harness stopped ({})", out.status)}));
                return 1;
            }
        }
    }
    0
}

/// The arguments of the calls of `f` in the program's examples whose
/// arguments are all literals of a scalar type (`fee(500)`), as harness seeds.
fn example_seeds(prog: &Program, f: &ast::FnDecl) -> Vec<Vec<i64>> {
    fn lit(e: &ast::Expr) -> Option<i64> {
        use ast::ExprKind as K;
        match &e.kind {
            K::Int(v) => Some(*v),
            K::Bool(b) => Some(*b as i64),
            K::Float(x) => Some(x.to_bits() as i64),
            K::Unary(ast::UnOp::Neg, x) => match x.kind {
                K::Int(v) => v.checked_neg(),
                K::Float(y) => Some((-y).to_bits() as i64),
                _ => None,
            },
            _ => None,
        }
    }
    fn walk(e: &ast::Expr, f: &ast::FnDecl, out: &mut Vec<Vec<i64>>) {
        use ast::ExprKind as K;
        if let K::Call(n, args) = &e.kind {
            if *n == f.name && args.len() == f.params.len() {
                if let Some(row) = args.iter().map(lit).collect::<Option<Vec<i64>>>() {
                    if !out.contains(&row) {
                        out.push(row);
                    }
                }
            }
        }
        ast::for_each_child(e, &mut |c| walk(c, f, out));
    }
    let scalar = f.params.iter().all(|p| matches!(prog.base(&p.ty), ast::TypeRef::Int | ast::TypeRef::Bool | ast::TypeRef::F64));
    let mut out = Vec::new();
    if !scalar {
        return out;
    }
    for g in prog.fns.iter().filter(|g| g.kind == FnKind::Example) {
        ast::for_each_expr(&g.body, &mut |e| walk(e, f, &mut out));
    }
    out
}

/// Build the property-based test harness with `seeds` (per C identifier, run
/// before the random inputs), run it for every testable function except
/// `skip`, and return one JSON result per function, named in Kei.
fn run_harness(
    prog: &Program,
    seeds: &HashMap<String, Vec<Vec<i64>>>,
    iterations: u64,
    seed: u64,
    skip: &[String],
    run: Run,
) -> Result<Vec<serde_json::Value>, String> {
    let Run { replay, .. } = run;
    let exe = build_harness(prog, seeds, iterations, seed, run)?;
    // A case that runs too long ends the harness with 124 after reporting
    // "timeout" for its function; run it again without the functions that
    // already have a result (each round finishes at least one function).
    let mut res: Vec<serde_json::Value> = Vec::new();
    loop {
        let mut done: Vec<String> =
            res.iter().filter(|v| v.get("replay").is_none()).filter_map(|v| v["fn"].as_str().map(str::to_string)).collect();
        done.extend(skip.iter().cloned());
        let mut cmd = Command::new(&exe);
        if replay {
            cmd.env("KEI_REPLAY", "1");
        }
        let out = cmd.args(&done).output().map_err(|e| e.to_string())?;
        let finished = |res: &[serde_json::Value]| res.iter().filter(|v| v.get("fn").is_some()).count();
        let before = finished(&res);
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                res.push(v);
            }
        }
        // a crash (a signal, or an exit status other than 0 for all passed, 1
        // for a failure and 124 for a timeout, such as the runtime giving up
        // on an allocation) must not read as "all passed"
        if !matches!(out.status.code(), Some(0 | 1 | 124)) {
            return Err(format!(
                "the property-based test harness crashed ({}) after {} result(s); not every function was tested",
                out.status,
                res.len()
            ));
        }
        // loop-head states are not results: a round that finished no
        // function must end the loop
        if out.status.code() != Some(124) || finished(&res) == before {
            break;
        }
    }
    // the harness reports C identifiers; generic instances (`id<Int>`) need
    // their Kei names back
    let kei_names: HashMap<String, String> = prog.fns.iter().map(|f| (names::c_ident(&f.name), f.name.clone())).collect();
    for v in res.iter_mut() {
        let mut name = v["fn"].as_str().unwrap_or("").to_string();
        if prog.find_fn(&name).is_none() {
            if let Some(n) = kei_names.get(&name) {
                name = n.clone();
                v["fn"] = json!(name);
            }
        }
        if let Some(f) = prog.find_fn(&name) {
            v["kind"] = json!(kind_label(f));
        }
        // the test of an extern's contract reports the extern (roadmap V9)
        if let Some(e) = name.strip_suffix(codegen::EXTERN_TEST) {
            v["fn"] = json!(e);
            v["kind"] = json!("extern");
        }
    }
    Ok(res)
}

/// One run of a simulation: the seed, how it ended, and what it printed.
struct SimRun {
    seed: u64,
    status: Option<i32>,
    signal: Option<i32>,
    timed_out: bool,
    stdout: String,
    stderr: String,
    steps: u64,
    time_ms: i64,
    schedule: String,
}

impl SimRun {
    fn ok(&self) -> bool {
        self.status == Some(0) && !self.timed_out
    }
    fn reason(&self) -> String {
        if self.timed_out {
            return format!("the run did not end within {SIM_WALL_SECS} s of real time");
        }
        match (self.status, self.signal) {
            (Some(101), _) => "a runtime check failed".into(),
            (Some(105), _) => "every task waits for another (deadlock)".into(),
            (Some(106), _) => "the program did not finish (livelock, or a loop that never ends)".into(),
            (Some(c), _) => format!("the program exited with status {c}"),
            (None, Some(s)) => format!("the program was killed by signal {s}"),
            _ => "the program did not run".into(),
        }
    }
    fn json(&self) -> serde_json::Value {
        json!({
            "seed": self.seed, "ok": self.ok(), "status": self.status, "signal": self.signal,
            "steps": self.steps, "time_ms": self.time_ms, "schedule": self.schedule,
            "stdout": self.stdout, "stderr": self.stderr,
        })
    }
}

/// Wall-clock limit for one simulated run (its virtual time is not limited).
const SIM_WALL_SECS: u64 = 60;

fn sim_run(bin: &Path, seed: u64) -> SimRun {
    let mut r = SimRun {
        seed,
        status: None,
        signal: None,
        timed_out: false,
        stdout: String::new(),
        stderr: String::new(),
        steps: 0,
        time_ms: 0,
        schedule: String::new(),
    };
    let child = Command::new(bin)
        .env("KEI_SIM_SEED", seed.to_string())
        .env("KEI_SIM_REPORT", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let Ok(mut child) = child else { return r };
    // read both pipes while the program runs, so that a full pipe cannot stall it
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let to = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out, &mut b);
        b
    });
    let te = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = std::io::Read::read_to_end(&mut err, &mut b);
        b
    });
    let start = std::time::Instant::now();
    let st = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed().as_secs() >= SIM_WALL_SECS => {
                let _ = child.kill();
                r.timed_out = true;
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(2)),
            Err(_) => break None,
        }
    };
    if let Some(st) = st {
        r.status = st.code();
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            r.signal = st.signal();
        }
    }
    r.stdout = String::from_utf8_lossy(&to.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&te.join().unwrap_or_default()).into_owned();
    // the runtime's last line names the interleaving (after a newline of
    // its own); what comes before it is the program's
    match stderr.rfind("\nkei-sim: seed=") {
        Some(at) => {
            for kv in stderr[at + 1..].split_whitespace() {
                match kv.split_once('=') {
                    Some(("steps", v)) => r.steps = v.parse().unwrap_or(0),
                    Some(("time_ms", v)) => r.time_ms = v.parse().unwrap_or(0),
                    Some(("schedule", v)) => r.schedule = v.to_string(),
                    _ => {}
                }
            }
            r.stderr = stderr[..at].trim_end_matches('\n').to_string();
        }
        None => r.stderr = stderr.trim_end_matches('\n').to_string(),
    }
    r
}

/// The C program of `kei test --simulate` (roadmap C4): `prog` with its
/// runtime checks on (a simulation is a test) and its tasks, main included,
/// run by the deterministic scheduler.
fn simulation_source(prog: &Program) -> String {
    let mut prog = codegen::erase_ghosts(prog);
    names::rename_program(&mut prog, &mut |_, s| names::c_ident_in_place(s));
    let mut cg = codegen::Cg::new(&prog, codegen::Mode::Checked);
    cg.set_prune_dead(true);
    cg.set_simulate(true);
    cg.program();
    cg.c_main();
    cg.finish()
}

/// The simulation of the program at `path` (`prog`), by compiler/gen or by
/// src/codegen.rs as `build_c` chooses.
fn simulation_c(path: &str, prog: &Program) -> String {
    if front::rust_codegen() {
        return simulation_source(prog);
    }
    match front::kei_simulation(path) {
        Ok(c) if !c.is_empty() => c,
        Ok(_) => {
            eprintln!("note: compiler/gen wrote no simulation; using the Rust code generator");
            simulation_source(prog)
        }
        Err(e) => {
            eprintln!("note: compiler/gen failed on the simulation ({e}); using the Rust code generator");
            simulation_source(prog)
        }
    }
}

/// `kei test --simulate`: builds the package's main for the deterministic
/// scheduler (roadmap C4) and runs it once per seed, from --seed on, -n
/// times. A run fails when it does not exit with status 0; the smallest
/// failing seed is reported, with the command that replays it.
fn cmd_simulate(path: &str, o: &Opts) -> i32 {
    if !front::rust_cli() && !front::rust_codegen() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).to_string();
        let (n, seed) = (o.n.to_string(), o.seed.to_string());
        let mut args = vec!["simulate", "-n", &n, "--seed", &seed, "--jobs", &cores];
        if o.json {
            args.push("--json");
        }
        return kei_command(&args, path, o);
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    if c.prog.find_fn("main").is_none() {
        let mut d = [Diag::error("K0211", Default::default(), "no `main` function in the main package")
            .with_hint("`kei test --simulate` runs the package's `main` under the deterministic scheduler")];
        emit(&mut d, &c.files, o.json, json!({}));
        return 1;
    }
    let csrc = simulation_c(path, &c.prog);
    let stem = format!("{}-sim", output_name(path));
    let c_path = write_temp_c(&csrc, &stem);
    let bin = work_dir().join(&stem);
    if let Err(e) = compile_c(&c_path, &bin, None, None, "-O2") {
        let mut d = [Diag::error("K0501", Default::default(), format!("C compiler failed:\n{e}"))];
        emit(&mut d, &c.files, o.json, json!({}));
        return 1;
    }
    let runs = o.n.max(1);
    let first = o.seed;
    // seeds run in parallel; the report names the smallest failing seed, so
    // it does not depend on how many run at once
    let next = std::sync::atomic::AtomicU64::new(0);
    let fail_at = std::sync::atomic::AtomicU64::new(u64::MAX);
    let results: std::sync::Mutex<Vec<SimRun>> = std::sync::Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(runs as usize);
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if k >= runs || k > fail_at.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let mut r = sim_run(&bin, first.wrapping_add(k));
                if !r.ok() {
                    fail_at.fetch_min(k, std::sync::atomic::Ordering::SeqCst);
                } else if runs > 1 {
                    // only a failure's output (or a single run's) is shown
                    r.stdout.clear();
                    r.stderr.clear();
                }
                results.lock().unwrap().push(r);
            });
        }
    });
    let _ = std::fs::remove_file(&bin);
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.seed.wrapping_sub(first));
    let failed = results.iter().find(|r| !r.ok());
    let done = match failed {
        Some(f) => f.seed.wrapping_sub(first) + 1,
        None => runs,
    };
    let max_steps = results.iter().map(|r| r.steps).max().unwrap_or(0);
    let max_time = results.iter().map(|r| r.time_ms).max().unwrap_or(0);
    if o.json {
        let mut out = json!({
            "path": path, "simulate": true, "seed": first, "runs": done, "ok": failed.is_none(),
            "max_steps": max_steps, "max_time_ms": max_time,
        });
        if let Some(f) = failed {
            out["failure"] = f.json();
        } else if runs == 1 {
            out["run"] = results[0].json();
        }
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else if let Some(f) = failed {
        if !f.stdout.is_empty() && runs == 1 {
            print!("{}", f.stdout);
        }
        let mut msg = format!(
            "{path}: error[K0402]: simulation failed with seed {} (run {} of {runs}): {}",
            f.seed,
            f.seed.wrapping_sub(first) + 1,
            f.reason()
        );
        for l in f.stderr.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev() {
            msg.push_str("\n    ");
            msg.push_str(l);
        }
        msg.push_str(&format!("\n  reproduce: kei test {path} --simulate --seed {} -n 1", f.seed));
        eprintln!("{msg}");
    } else {
        if runs == 1 {
            print!("{}", results[0].stdout);
        }
        eprintln!(
            "  pass    simulation of `main` ({runs} seed{} from {first}; at most {max_steps} scheduling steps and {max_time} ms of virtual time)",
            if runs == 1 { "" } else { "s" }
        );
    }
    if failed.is_some() {
        1
    } else {
        0
    }
}

/// `kei test`: in keifront (ADR 0071, roadmap R6d5, R6d7); here with
/// `KEI_RUST_CLI=1`, `KEI_RUST_CODEGEN=1` or the Rust verifier.
fn cmd_test(path: &str, o: &Opts) -> i32 {
    if front::rust_cli() || front::rust_codegen() || !verify::kei_verifier() {
        return cmd_test_rust(path, o);
    }
    let (n, seed, depth, states) = (o.n.to_string(), o.seed.to_string(), o.depth.to_string(), o.max_states.to_string());
    let (sequences, steps) = (o.sequences.to_string(), o.steps.to_string());
    let mut args =
        vec!["test", "-n", &n, "--seed", &seed, "--depth", &depth, "--max-states", &states, "--sequences", &sequences, "--steps", &steps];
    if o.json {
        args.push("--json");
    }
    match front::kei_cli(&args, path) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

/// `kei check-protocol`: in keifront (ADR 0071, roadmap R6d7); here with
/// `KEI_RUST_CLI=1`, `KEI_RUST_CODEGEN=1` or the Rust verifier.
fn cmd_check_protocol(path: &str, o: &Opts) -> i32 {
    if front::rust_cli() || front::rust_codegen() || !verify::kei_verifier() {
        return match front(path, o) {
            Ok(c) => protocols::cmd(path, &c.prog, &c.files, &o.bounds(), o.json),
            Err(code) => code,
        };
    }
    let (depth, states, sequences, steps, seed) =
        (o.depth.to_string(), o.max_states.to_string(), o.sequences.to_string(), o.steps.to_string(), o.seed.to_string());
    let mut args =
        vec!["check-protocol", "--depth", &depth, "--max-states", &states, "--sequences", &sequences, "--steps", &steps, "--seed", &seed];
    if o.json {
        args.push("--json");
    }
    match front::kei_cli(&args, path) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

fn cmd_test_rust(path: &str, o: &Opts) -> i32 {
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let res = match run_tests(Some(path), &c.prog, o, &load_regressions(path, &c.prog)) {
        Ok(r) => r,
        Err(e) => {
            let mut d = [Diag::error("K0501", Default::default(), e)];
            emit(&mut d, &c.files, o.json, json!({}));
            return 1;
        }
    };
    // protocols are explored and actors tested as part of testing (roadmap V7, V8)
    let protos = match protocols::run(Some(path), &c.prog, &o.bounds(), true) {
        Ok(r) => r,
        Err(e) => {
            let mut d = [Diag::error("K0501", Default::default(), e)];
            emit(&mut d, &c.files, o.json, json!({}));
            return 1;
        }
    };
    let mut pdiags = protocols::diags(&protos, &o.bounds());
    for d in pdiags.iter_mut() {
        d.file = c.files.get(d.file_id as usize).cloned().unwrap_or_default();
    }
    // `gave_up` (too few inputs satisfied the precondition) is a warning, not a failure
    let ok = res.iter().all(|v| v["status"] != "fail") && !pdiags.iter().any(|d| d.severity == "error");
    if o.json {
        let mut out = json!({"path": path, "seed": o.seed, "results": res, "ok": ok});
        if !protos.is_empty() {
            out["protocols"] = protocols::summary(&protos, o.depth);
            out["actors"] = protocols::actor_summary(&protos);
            out["diagnostics"] = json!(pdiags);
        }
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
    } else {
        for l in protocols::lines(&protos, o.depth) {
            eprintln!("{l}");
        }
        for d in &pdiags {
            eprintln!("{}", d.render());
        }
        for v in &res {
            let kind = v["kind"].as_str().unwrap_or("");
            let name = v["fn"].as_str().unwrap_or("");
            match v["status"].as_str().unwrap_or("") {
                "pass" if kind == "example" => eprintln!("  pass    example `{name}`"),
                "pass" => eprintln!(
                    "  pass    {kind} `{name}` ({} cases, {} discarded, {} SMT seeds)",
                    v["tests"],
                    v["discarded"],
                    v["smt_seeds"].as_u64().unwrap_or(0)
                ),
                "weak" => eprintln!(
                    "  pass    {kind} `{name}` ({} cases, {} discarded; the precondition rejects most random inputs)",
                    v["tests"],
                    v["discarded"]
                ),
                "timeout" => eprintln!(
                    "  warning {kind} `{name}`: testing stopped after {} cases: the next input ran longer than {} s (reproduce: kei test {path} --seed {})\n    hint: bound the inputs with `requires` (e.g. a fuel or size limit) so every case finishes quickly",
                    v["tests"],
                    v["seconds"],
                    o.seed
                ),
                "gave_up" => eprintln!(
                    "  warning {kind} `{name}`: not tested, only {} random inputs satisfied the precondition ({} discarded)\n    hint: add a property with simpler inputs, or loosen the precondition",
                    v["tests"],
                    v["discarded"]
                ),
                _ => {
                    let file =
                        c.prog.find_fn(name).map(|f| c.files.get(f.span.file as usize).cloned().unwrap_or_default()).unwrap_or_default();
                    eprintln!(
                        "{file}:{}: error[K0401]: property-based test failed for `{name}`: {}\n  minimal input: {}\n  reproduce: kei test {path} --seed {}",
                        v["line"],
                        v["message"].as_str().unwrap_or(""),
                        v["input"],
                        o.seed
                    )
                }
            }
        }
        eprintln!(
            "{}",
            match (ok, protos.is_empty()) {
                (true, true) => "all property-based tests passed",
                (true, false) => "all property-based tests passed and every protocol holds",
                (false, true) => "property-based tests failed",
                (false, false) => "property-based tests or protocol checks failed",
            }
        );
    }
    if ok {
        0
    } else {
        1
    }
}

fn cmd_cert(path: &str, o: &Opts) -> i32 {
    if !(front::rust_cli() || front::rust_codegen() || !verify::kei_verifier()) {
        return cert_by_front(path, o);
    }
    let c = match front(path, o) {
        Ok(c) => c,
        Err(code) => return code,
    };
    let mut src = Vec::new();
    for f in c.files.iter().skip(1) {
        src.extend(f.as_bytes());
        src.extend(std::fs::read(f).unwrap_or_default());
    }
    let mut out = verify::verify_fresh(&c.source(path), o.timeout);
    lean_discharge(path, &mut out);
    for d in out.diags.iter_mut() {
        d.file = c.files.get(d.file_id as usize).cloned().unwrap_or_default();
    }
    // A harness that cannot be built must not look like "no tests to run".
    let tests = match run_tests(Some(path), &c.prog, o, &load_regressions(path, &c.prog)) {
        Ok(t) => t,
        Err(e) => {
            out.diags.push(Diag::error("K0501", Default::default(), format!("property-based tests could not be built:\n{e}")));
            Vec::new()
        }
    };
    // protocols (roadmap V7): explored to the default depth, guard mutants
    // included; actors (V8): tested with random action sequences
    let protos = match protocols::run(Some(path), &c.prog, &o.bounds(), true) {
        Ok(r) => r,
        Err(e) => {
            out.diags.push(Diag::error("K0501", Default::default(), format!("the protocol explorer could not be built:\n{e}")));
            protocols::Report::default()
        }
    };
    for mut d in protocols::diags(&protos, &o.bounds()) {
        d.file = c.files.get(d.file_id as usize).cloned().unwrap_or_default();
        out.diags.push(d);
    }
    // `--spec-check`: each function's spec quality (roadmap V3); off by
    // default because mutation testing re-proves every body several times
    let spec: Option<Vec<specq::FnSpecReport>> = o.spec_check.then(|| {
        let proved = out.reports.iter().filter(|r| r.status == verify::Status::Proved).map(|r| r.name.clone()).collect();
        let (reps, missing) = specq::check(path, &c.prog, probe_timeout(o), &proved);
        if missing {
            out.diags.push(Diag::error("K0303", Default::default(), "z3 could not be run for the spec check".to_string()));
        }
        reps
    });
    // whether each contract decides the function's observable behaviour,
    // so that `kei review` knows when a changed body needs a reader (ADR 0053)
    let determined = specq::determined(path, &c.prog, probe_timeout(o));
    let mut entries = Vec::new();
    let mut escapes = Vec::new();
    if o.timeout > DEFAULT_TIMEOUT {
        escapes.push(json!({"kind": "timeout_raised", "name": format!("{} ms", o.timeout)}));
    }
    if o.lowered_bounds() && !protos.is_empty() {
        let b = o.bounds();
        escapes.push(json!({"kind": "protocol_bounds_lowered",
            "name": format!("depth {}, max-states {}, sequences {}, steps {}", b.depth, b.max_states, b.sequences, b.steps)}));
    }
    // how many examples call each function (roadmap X7)
    let graph = ast::call_graph(&c.prog);
    let mut examples: HashMap<&str, usize> = HashMap::new();
    for (i, _) in c.prog.fns.iter().enumerate().filter(|(_, g)| g.kind == FnKind::Example) {
        let mut callees = graph[i].clone();
        callees.sort_unstable();
        callees.dedup();
        for j in callees {
            *examples.entry(c.prog.fns[j].name.as_str()).or_default() += 1;
        }
    }
    let mut ok = true;
    for f in c.prog.fns.iter().filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) && !f.name.contains('.')) {
        let rep = out.reports.iter().find(|r| r.name == f.name);
        let t = tests.iter().find(|v| v["fn"] == f.name.as_str());
        let proved = rep.map(|r| r.status == verify::Status::Proved).unwrap_or(false);
        let tested = t.map(|v| v["status"] == "pass" || v["status"] == "weak");
        let lean = rep.is_some_and(|r| r.lean > 0);
        let level = match (proved, tested) {
            (true, Some(true)) if lean => "proved(lean)+tested",
            (true, _) if lean => "proved(lean)",
            (true, Some(true)) => "proved+tested",
            (true, _) => "proved",
            (false, Some(true)) => "tested",
            _ if t.is_some_and(|v| v["status"] == "fail") || rep.is_some_and(|r| r.status == verify::Status::Failed) => "failed",
            _ => "unverified",
        };
        if level == "failed" || level == "unverified" {
            ok = false;
        }
        let diverges = has_diverging_loop(&f.body);
        if diverges {
            escapes.push(json!({"kind": "diverging_loop", "name": f.name}));
        }
        if f.kind == FnKind::Property && !proved {
            escapes.push(json!({"kind": "unproven_property", "name": f.name}));
        }
        entries.push(json!({
            "name": f.name,
            "kind": kind_label(f),
            // a comparison generated from a type's structure (ADR 0052) has
            // no source file of its own
            "file": if generated_eq(&f.name) { None } else { c.files.get(f.span.file as usize) },
            "generated": generated_eq(&f.name),
            "level": level,
            "proof": rep,
            "test": t,
            "public": f.public,
            "contract": {
                "requires": f.requires.len(),
                "ensures": f.ensures.len(),
                "hash": contract_hash(f),
                "text": if f.kind == FnKind::Example { example_source(c.files.get(f.span.file as usize), f.span.line) } else { pretty::contract(f) },
                "uses": contract_uses(&c.prog, f),
            },
            "body_hash": body_hash(f),
            "examples": examples.get(f.name.as_str()).copied().unwrap_or(0),
            "diverges": diverges,
            "capabilities": capabilities(f),
            // lines where the body makes a secret public (ADR 0064)
            "declassifies": f.declassifies.iter().map(|s| s.line).collect::<Vec<_>>(),
            "determined": determined.get(&f.name),
            "calls": calls_of(&c.prog, &graph, f),
        }));
        if let Some(reps) = &spec {
            let e = entries.last_mut().unwrap();
            let r = reps.iter().find(|r| r.name == f.name);
            if r.is_some_and(|r| r.vacuous == Some(true)) {
                ok = false;
            }
            e["spec_strength"] = json!(r.and_then(|r| r.spec_strength));
            e["spec"] = json!(r);
        }
    }
    let mut trusted_base = vec!["kei compiler (this version)", "SMT solver", "C compiler", "kei runtime (arrays, strings, println)"];
    if c.prog.fns.iter().any(|f| f.kind == FnKind::Extern && f.name.rsplit('.').next().unwrap_or(&f.name).starts_with("crypto_")) {
        trusted_base.push("HACL* verified C for std/crypto (runtime/hacl, see its header for the commit)");
    }
    if c.prog.fns.iter().any(|f| f.kind == FnKind::Extern && codegen::is_mlkem_extern(f.name.rsplit('.').next().unwrap_or(&f.name))) {
        trusted_base.push("libcrux verified C for ML-KEM and SHA-3 in std/crypto (runtime/libcrux, see its header for the commit)");
    }
    if c.prog.fns.iter().any(|f| f.kind == FnKind::Extern && codegen::is_mldsa_extern(f.name.rsplit('.').next().unwrap_or(&f.name))) {
        trusted_base.push("mldsa-native C (CBMC-proved free of undefined behaviour) for ML-DSA in std/crypto (runtime/mldsa, see its header for the version)");
    }
    if out.reports.iter().any(|r| r.lean > 0) {
        trusted_base.push("Lean 4 kernel and Kei's translation of obligations to Lean (proved(lean), see src/lean.rs)");
    }
    // the evidence for each trusted extern (roadmap V9): its contract
    // tested against the C implementation, or why it cannot be
    // ... and a contract no result can meet is never good evidence: were
    // the C code to return, every caller's later code would be vacuous (ADR 0055)
    let extern_fns: Vec<&ast::FnDecl> = c.prog.fns.iter().filter(|f| f.kind == FnKind::Extern).collect();
    let impossible = specq::unsatisfiable(path, &c.prog, &extern_fns, probe_timeout(o));
    let externs: Vec<serde_json::Value> = extern_fns
        .iter()
        .map(|f| {
            let row = tests.iter().find(|v| v["kind"] == "extern" && v["fn"] == f.name.as_str());
            if impossible.contains(&f.name) {
                ok = false;
                return json!({"name": f.name, "evidence": "failed: no result can meet its ensures"});
            }
            let evidence = match (codegen::extern_untestable(f), row) {
                (Some(why), _) => format!("untested: {why}"),
                (None, row) => match row {
                    None => {
                        ok = false;
                        "untested: no test result".to_string()
                    }
                    Some(v) if v["status"] == "pass" || v["status"] == "weak" => format!("tested({}, {})", v["tests"], o.seed),
                    Some(v) if v["status"] == "fail" => {
                        ok = false;
                        format!("failed: {} (input {})", v["message"].as_str().unwrap_or(""), v["input"])
                    }
                    Some(v) => format!("untested: {} after {} tests", v["status"].as_str().unwrap_or(""), v["tests"]),
                },
            };
            json!({"name": f.name, "evidence": evidence})
        })
        .collect();
    let cert = json!({
        "kei_cert_version": 1,
        "kei_version": VERSION,
        "path": path,
        "files": c.files.iter().skip(1).collect::<Vec<_>>(),
        "source_hash_fnv1a64": format!("{:016x}", fnv1a(&src)),
        // the bundled solver by name, not by where this machine installed it
        "solver": if std::env::var_os("KEI_Z3").is_none() && bundled("z3").is_some() { "z3 (bundled)".to_string() } else { verify::z3_path() },
        "test_seed": o.seed,
        "test_iterations": o.n,
        "trusted_base": trusted_base,
        "trusted_externs": externs,
        "assumed": [],
        "escapes": escapes,
        "functions": entries,
        "protocols": protocols::summary(&protos, o.depth),
        "actors": protocols::actor_summary(&protos),
        "definitions": definitions(&c.prog, &c.files),
        // the contracts are frozen and match (roadmap X5); otherwise
        // loading would have stopped with K0604
        "spec_lock": speclock::summary(path),
        "ok": ok && !out.diags.iter().any(|d| d.severity == "error"),
        "diagnostics": out.diags,
    });
    println!("{}", serde_json::to_string_pretty(&cert).unwrap());
    if ok {
        0
    } else {
        1
    }
}

/// `kei cert` in keifront (ADR 0071, roadmap R6d12): the bounds, this
/// version and the solver as the certificate names it.
fn cert_by_front(path: &str, o: &Opts) -> i32 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let solver =
        if std::env::var_os("KEI_Z3").is_none() && bundled("z3").is_some() { "z3 (bundled)".to_string() } else { verify::z3_path() };
    let mut args: Vec<String> = vec!["cert".into(), "--timeout".into(), o.timeout.to_string(), "--jobs".into(), cores.to_string()];
    for (flag, v) in [
        ("-n", o.n.to_string()),
        ("--seed", o.seed.to_string()),
        ("--depth", o.depth.to_string()),
        ("--max-states", o.max_states.to_string()),
        ("--sequences", o.sequences.to_string()),
        ("--steps", o.steps.to_string()),
        ("--kei-version", VERSION.to_string()),
        ("--solver", solver),
    ] {
        args.extend([flag.to_string(), v]);
    }
    if o.json {
        args.push("--json".into());
    }
    if o.spec_check {
        args.push("--spec-check".into());
    }
    args.push(path.into());
    let all: Vec<&str> = args.iter().map(String::as_str).collect();
    match front::kei_cli_args(&all) {
        Ok(code) => code,
        Err((mut d, files)) => {
            emit(&mut d, &files, o.json, json!({"ok": false}));
            1
        }
    }
}

/// Whether a function body contains a `decreases *` loop.
fn has_diverging_loop(body: &[ast::Stmt]) -> bool {
    body.iter().any(|s| match &s.kind {
        ast::StmtKind::While { decreases, body, .. } => decreases.as_ref().is_some_and(ast::is_diverging) || has_diverging_loop(body),
        ast::StmtKind::If { then_b, else_b, .. } => has_diverging_loop(then_b) || has_diverging_loop(else_b),
        ast::StmtKind::Match { arms, .. } => arms.iter().any(|(_, b)| has_diverging_loop(b)),
        ast::StmtKind::Scope { body, .. } => has_diverging_loop(body),
        ast::StmtKind::Select { arms, after } => {
            arms.iter().any(|(_, b)| has_diverging_loop(b)) || after.as_ref().is_some_and(|a| has_diverging_loop(&a.body))
        }
        _ => false,
    })
}

/// Hash of what callers rely on: parameter and result types, `requires`,
/// `ensures` and `decreases`, independent of source positions and layout.
/// How reports name a function's kind: `function`, `property`, `lemma`, `spec`
/// or `opaque spec`.
fn kind_label(f: &ast::FnDecl) -> &'static str {
    match f.kind {
        FnKind::Function => "function",
        FnKind::Property => "property",
        FnKind::Lemma => "lemma",
        FnKind::Example => "example",
        FnKind::Spec if f.opaque => "opaque spec",
        FnKind::Spec => "spec",
        FnKind::Extern => "extern",
    }
}

/// The functions of the package that `f` calls, sorted, each once.
fn calls_of(prog: &ast::Program, graph: &[Vec<usize>], f: &ast::FnDecl) -> Vec<String> {
    let Some(i) = prog.fns.iter().position(|g| std::ptr::eq(g, f)) else { return Vec::new() };
    // code only: spec fns (and the generated comparisons) are definitions,
    // which `kei review` follows through `contract.uses`
    let mut v: Vec<String> = graph[i]
        .iter()
        .map(|&j| &prog.fns[j])
        .filter(|g| g.kind == FnKind::Function && !g.name.contains('.'))
        .map(|g| g.name.clone())
        .collect();
    v.sort();
    v.dedup();
    v
}

fn contract_hash(f: &ast::FnDecl) -> String {
    use sha2::{Digest, Sha256};
    let mut t = String::new();
    for p in &f.params {
        t.push_str(&astdump::ty(&p.ty));
        t.push(',');
    }
    t.push_str("->");
    t.push_str(&astdump::ty(&f.ret));
    for (tag, es) in [("R", &f.requires), ("E", &f.ensures)] {
        for e in es.iter() {
            t.push_str(tag);
            t.push_str(&astdump::expr(e));
        }
    }
    if let Some(d) = &f.decreases {
        t.push('D');
        t.push_str(&astdump::expr(d));
    }
    // an example states its expectation in its body (ADR 0038)
    if f.kind == FnKind::Example {
        t.push('B');
        t.push_str(&astdump::body(&f.body));
    }
    let t = strip_positions(&t);
    let h = Sha256::digest(t.as_bytes());
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Source lines of an `example`, from its header to the brace that closes
/// it: the example's body is what a reviewer reads (ADR 0038).
fn example_source(file: Option<&String>, line: u32) -> Vec<String> {
    let Some(src) = file.and_then(|p| std::fs::read_to_string(p).ok()) else { return vec![] };
    let mut out = vec![];
    let mut depth = 0i64;
    for l in src.lines().skip(line.saturating_sub(1) as usize) {
        out.push(l.trim_end().to_string());
        let mut in_str = false;
        let mut esc = false;
        let cs: Vec<char> = l.chars().collect();
        for (k, &ch) in cs.iter().enumerate() {
            match ch {
                _ if esc => esc = false,
                '\\' if in_str => esc = true,
                '"' => in_str = !in_str,
                '/' if !in_str && cs.get(k + 1) == Some(&'/') => break,
                '{' if !in_str => depth += 1,
                '}' if !in_str => depth -= 1,
                _ => {}
            }
        }
        if depth <= 0 && out.iter().any(|x| x.contains('{')) {
            break;
        }
    }
    out
}

/// Hash of a function body, independent of source positions and layout.
/// The capabilities a function takes (ADR 0029): `["Io"]` means all of them,
/// `[]` a function that cannot touch the outside world.
fn capabilities(f: &ast::FnDecl) -> Vec<String> {
    // a named set (ADR 0057) is listed by its members
    let mut caps: Vec<String> = f
        .params
        .iter()
        .filter(|p| p.ty.is_cap() || p.ty.is_chan())
        .flat_map(|p| match &p.ty {
            ast::TypeRef::Cap(c) => ast::cap_members(c).map(String::from).collect(),
            t => vec![ast::type_name(t)],
        })
        .collect();
    caps.sort();
    caps.dedup();
    caps
}

fn body_hash(f: &ast::FnDecl) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(strip_positions(&astdump::body(&f.body)).as_bytes());
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Functions whose definition gives a contract its meaning: the `spec fn`s
/// and expression functions (`{ return e }`) that the contract calls,
/// directly or through other such functions.
fn contract_uses(prog: &Program, f: &ast::FnDecl) -> Vec<String> {
    let fns: HashMap<&str, &ast::FnDecl> = prog.fns.iter().map(|g| (g.name.as_str(), g)).collect();
    let mut todo: Vec<&ast::Expr> = f.requires.iter().chain(&f.ensures).chain(&f.decreases).collect();
    let mut seen: Vec<String> = vec![];
    while let Some(e) = todo.pop() {
        let mut calls = vec![];
        calls_in(e, &mut calls);
        for n in calls {
            let Some(g) = fns.get(n.as_str()) else { continue };
            // generated structural equality follows the type, not a definition to read
            if seen.contains(&n) || g.name == f.name || generated_eq(&n) {
                continue;
            }
            let body = if g.kind == FnKind::Spec || g.kind == FnKind::Function { g.expr_body() } else { None };
            if let Some(b) = body {
                seen.push(n);
                todo.push(b);
            }
        }
    }
    seen.sort();
    seen
}

fn calls_in(e: &ast::Expr, out: &mut Vec<String>) {
    use ast::ExprKind as K;
    match &e.kind {
        K::Call(n, args) => {
            out.push(n.clone());
            args.iter().for_each(|a| calls_in(a, out));
        }
        K::Unary(_, x) | K::Field(x, _) | K::Is(x, _) => calls_in(x, out),
        K::Binary(_, x, y) | K::Index(x, y) => {
            calls_in(x, out);
            calls_in(y, out);
        }
        K::Quant(_, _, lo, hi, b) => {
            calls_in(lo, out);
            calls_in(hi, out);
            calls_in(b, out);
        }
        K::ArrayLit(xs) => xs.iter().for_each(|a| calls_in(a, out)),
        K::StructLit(_, fs) => fs.iter().for_each(|(_, a)| calls_in(a, out)),
        K::Match(s, arms) => {
            calls_in(s, out);
            arms.iter().for_each(|(_, a)| calls_in(a, out));
        }
        _ => {}
    }
}

/// The structural equality the front end generates for `==` on a type in a
/// contract (ADR 0013): it follows the type, so it is not a definition to read.
fn generated_eq(name: &str) -> bool {
    comparison_op(name).is_some()
        || name.starts_with("__tag<")
        || name.starts_with("__tagc<")
        || is_hash_helper(name)
        || is_show_helper(name)
}

/// A generated `to_str` (L7b): `__showc<T>` or the builtin of a base type.
pub(crate) fn is_show_helper(name: &str) -> bool {
    name.starts_with("__showc<") || crate::verify::show_builtin(name).is_some()
}

/// A generated hash (L7b): `__hash<T>`, `__hashc<T>` or the builtin of a
/// base type, which all stand for `hash_of(x)`.
pub(crate) fn is_hash_helper(name: &str) -> bool {
    name.starts_with("__hash<") || name.starts_with("__hashc<") || name == "__hash_mix" || crate::verify::prim_hash(name).is_some()
}

/// The operator a generated comparison stands for (`__le<T>` is `<=`,
/// `__eqc<T>` the `==` of code, `__str_le` the order of `Str`; ADR 0052),
/// or None for other names.
pub(crate) fn comparison_op(name: &str) -> Option<&'static str> {
    match name {
        "__str_le" => return Some("<="),
        "__str_lt" => return Some("<"),
        _ => {}
    }
    let kind = name.strip_prefix("__")?.split('<').next()?;
    if !name.ends_with('>') {
        return None;
    }
    match kind {
        "eq" | "eqc" => Some("=="),
        "ne" | "nec" => Some("!="),
        "le" | "lec" => Some("<="),
        "lt" | "ltc" => Some("<"),
        _ => None,
    }
}

/// The definitions that contracts of this package rely on (see
/// [`contract_uses`]), with their text and a hash of what they mean.
fn definitions(prog: &Program, files: &[String]) -> Vec<serde_json::Value> {
    let mut used: Vec<String> = prog.fns.iter().flat_map(|f| contract_uses(prog, f)).collect();
    used.extend(prog.fns.iter().filter(|f| f.kind == FnKind::Spec).map(|f| f.name.clone()));
    used.sort();
    used.dedup();
    let mut out = vec![];
    for f in prog.fns.iter().filter(|f| used.contains(&f.name) && !f.name.contains('.') && !generated_eq(&f.name)) {
        let mut text = pretty::contract(f);
        if let Some(b) = f.expr_body() {
            text.push(format!("    = {}", pretty::expr(b)));
        }
        use sha2::{Digest, Sha256};
        let h = Sha256::digest(format!("{}|{}", contract_hash(f), body_hash(f)).as_bytes());
        out.push(json!({
            "name": f.name,
            "kind": kind_label(f),
            "file": files.get(f.span.file as usize),
            "public": f.public,
            "text": text,
            "hash": h.iter().take(8).map(|b| format!("{b:02x}")).collect::<String>(),
        }));
    }
    out
}

/// Remove the `@line:col` markers that astdump puts on every node (not
/// the text of string literals, which may contain `@1`).
fn strip_positions(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = String::with_capacity(s.len());
    let mut i = 0;
    let mut in_str = false;
    while i < b.len() {
        if in_str {
            if b[i] == b'\\' && i + 1 < b.len() {
                // the escaped character, whatever its length
                let n = 1 + s[i + 1..].chars().next().map(char::len_utf8).unwrap_or(1);
                o.push_str(&s[i..i + n]);
                i += n;
                continue;
            }
            if b[i] == b'"' {
                in_str = false;
            }
            let n = s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            o.push_str(&s[i..i + n]);
            i += n;
            continue;
        }
        if b[i] == b'"' {
            in_str = true;
            o.push('"');
            i += 1;
            continue;
        }
        if b[i] == b'@' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b':') {
                i += 1;
            }
            if o.ends_with(' ') {
                o.pop();
            }
            continue;
        }
        let n = s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        o.push_str(&s[i..i + n]);
        i += n;
    }
    o
}

/// Every certificate in a file (`kei cert dir/...` writes one per package).
fn read_certs(file: &str) -> Result<Vec<serde_json::Value>, String> {
    let s = std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
    serde_json::Deserializer::from_str(&s)
        .into_iter::<serde_json::Value>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{file}: not a certificate stream: {e}"))
}

/// `kei cert --diff OLD NEW`: what changed in assurance between two
/// certificate streams. Lowered levels, removed functions, new escapes and new
/// trusted externs fail (K0603); contract changes are listed for review.
fn cert_diff(old: &str, new: &str, as_json: bool) -> i32 {
    let (old, new) = match (read_certs(old), read_certs(new)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return fail(e),
    };
    type Index = HashMap<String, serde_json::Value>;
    fn index(certs: &[serde_json::Value]) -> (Index, Vec<String>, Vec<String>) {
        let mut fns = HashMap::new();
        let mut escapes = vec![];
        let mut externs = vec![];
        for c in certs {
            let path = c["path"].as_str().unwrap_or("");
            for f in c["functions"].as_array().into_iter().flatten() {
                fns.insert(format!("{path}::{}", f["name"].as_str().unwrap_or("")), f.clone());
            }
            for e in c["escapes"].as_array().into_iter().flatten() {
                escapes.push(format!("{path}::{}:{}", e["kind"].as_str().unwrap_or(""), e["name"].as_str().unwrap_or("")));
            }
            for e in c["trusted_externs"].as_array().into_iter().flatten() {
                externs.push(format!("{path}::{}", review::extern_name(e)));
            }
        }
        (fns, escapes, externs)
    }
    let (ofns, oesc, oext) = index(&old);
    let (nfns, nesc, next) = index(&new);
    let mut changes = vec![];
    let mut keys: Vec<&String> = ofns.keys().chain(nfns.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        match (ofns.get(k), nfns.get(k)) {
            (Some(a), Some(b)) => {
                let (la, lb) = (a["level"].as_str().unwrap_or(""), b["level"].as_str().unwrap_or(""));
                if review::level_rank(lb) < review::level_rank(la) {
                    changes.push(json!({"kind": "level_lowered", "name": k, "from": la, "to": lb, "fails": true}));
                } else if review::level_rank(lb) > review::level_rank(la) {
                    changes.push(json!({"kind": "level_raised", "name": k, "from": la, "to": lb, "fails": false}));
                }
                // a function that can now touch more of the outside world
                let caps = |f: &serde_json::Value| -> Vec<String> {
                    f["capabilities"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
                };
                let (ca, cb) = (caps(a), caps(b));
                let added: Vec<&String> = cb.iter().filter(|c| !ca.contains(c) && !ca.iter().any(|x| x == "Io")).collect();
                if !a["capabilities"].is_null() && !added.is_empty() {
                    let list: Vec<&str> = added.iter().map(|c| c.as_str()).collect();
                    changes.push(json!({"kind": "capabilities_added", "name": k, "to": list.join(", "), "fails": false, "note": "the function can now touch more of the outside world"}));
                }
                // a function that makes more secrets public (ADR 0064)
                let count = |f: &serde_json::Value| f["declassifies"].as_array().map_or(0, |v| v.len());
                if count(b) > count(a) {
                    changes.push(json!({"kind": "declassify_added", "name": k, "to": count(b), "fails": false, "note": "the function makes more secret values public: read each `declassify`"}));
                } else if count(b) > 0 && a["body_hash"] != b["body_hash"] {
                    changes.push(json!({"kind": "declassify_changed", "name": k, "to": count(b), "fails": false, "note": "the body of a function that makes secret values public changed: read each `declassify`"}));
                }
                // certificates older than V10 carry no contract hash
                if !a["contract"]["hash"].is_null() && a["contract"]["hash"] != b["contract"]["hash"] {
                    changes.push(json!({"kind": "contract_changed", "name": k, "fails": false, "note": "review the new contract"}));
                }
            }
            (Some(a), None) => {
                changes.push(json!({"kind": "removed", "name": k, "from": a["level"], "fails": true}));
            }
            (None, Some(b)) => {
                changes.push(json!({"kind": "added", "name": k, "to": b["level"], "fails": false}));
                let n = b["declassifies"].as_array().map_or(0, |v| v.len());
                if n > 0 {
                    changes.push(json!({"kind": "declassify_added", "name": k, "to": n, "fails": false, "note": "the new function makes secret values public: read each `declassify`"}));
                }
            }
            (None, None) => {}
        }
    }
    // frozen contracts (roadmap X5): a record that disappears lowers the
    // assurance; a changed one changes what is frozen and needs review
    let locks = |certs: &[serde_json::Value]| -> std::collections::BTreeMap<String, serde_json::Value> {
        certs
            .iter()
            .filter(|c| !c["spec_lock"].is_null())
            .map(|c| (c["path"].as_str().unwrap_or("").to_string(), c["spec_lock"]["hash"].clone()))
            .collect()
    };
    let (olocks, nlocks) = (locks(&old), locks(&new));
    for (p, h) in &olocks {
        match nlocks.get(p) {
            None => changes.push(json!({"kind": "spec_lock_removed", "name": p, "fails": true, "note": "the contracts are no longer frozen"})),
            Some(n) if n != h => changes.push(json!({"kind": "spec_lock_changed", "name": p, "fails": false, "note": "the frozen contracts changed: check that a human accepted them"})),
            _ => {}
        }
    }
    for p in nlocks.keys().filter(|p| !olocks.contains_key(*p)) {
        changes.push(json!({"kind": "spec_lock_added", "name": p, "fails": false, "note": "the contracts are now frozen"}));
    }
    // a changed `spec fn` (or expression function used in contracts) changes
    // what the contracts that use it mean, although their text stays the same
    let defs = |certs: &[serde_json::Value]| -> HashMap<String, serde_json::Value> {
        let mut m = HashMap::new();
        for c in certs {
            let path = c["path"].as_str().unwrap_or("");
            for d in c["definitions"].as_array().into_iter().flatten() {
                m.insert(format!("{path}::{}", d["name"].as_str().unwrap_or("")), d["hash"].clone());
            }
        }
        m
    };
    let (odefs, ndefs) = (defs(&old), defs(&new));
    let mut dkeys: Vec<&String> = odefs.keys().filter(|k| ndefs.get(*k).is_some_and(|h| h != &odefs[*k])).collect();
    dkeys.sort();
    for k in dkeys {
        changes.push(
            json!({"kind": "definition_changed", "name": k, "fails": false, "note": "contracts that use it now mean something else"}),
        );
    }
    // the assurance of each protocol's invariants (ADR 0054): proved by
    // induction, every reachable state explored, or only up to a depth
    let passur = |certs: &[serde_json::Value]| -> HashMap<String, String> {
        let mut m = HashMap::new();
        for c in certs {
            let path = c["path"].as_str().unwrap_or("");
            for pr in c["protocols"].as_array().into_iter().flatten() {
                if let Some(a) = pr["assurance"].as_str() {
                    m.insert(format!("{path}::{}", pr["name"].as_str().unwrap_or("")), a.to_string());
                }
            }
        }
        m
    };
    let (opa, npa) = (passur(&old), passur(&new));
    let mut pkeys: Vec<&String> = opa.keys().collect();
    pkeys.sort();
    for k in pkeys {
        let (a, b) = (&opa[k], npa.get(k).cloned().unwrap_or_default());
        if protocols::assurance_rank(&b) < protocols::assurance_rank(a) {
            changes.push(json!({"kind": "protocol_assurance_lowered", "name": k, "from": a, "to": b, "fails": true}));
        }
    }
    // certificates older than V10 do not list escapes: nothing to compare with
    let old_lists_escapes = old.iter().all(|c| c.get("escapes").is_some());
    for e in nesc.iter().filter(|e| old_lists_escapes && !oesc.contains(e)) {
        changes.push(json!({"kind": "escape_added", "name": e, "fails": true}));
    }
    // an extern is trusted once for the whole program: a new package that
    // uses an already trusted extern (std/os.print) adds no new trust
    let extern_name = |e: &String| e.split_once("::").map(|(_, n)| n.to_string()).unwrap_or_default();
    let old_externs: std::collections::HashSet<String> = oext.iter().map(extern_name).collect();
    for e in next.iter().filter(|e| !old_externs.contains(&extern_name(e))) {
        changes.push(json!({"kind": "trusted_extern_added", "name": e, "fails": true}));
    }
    // the evidence for a trusted extern (roadmap V9): tested before and
    // failed or untested now lowers the assurance
    let evidence = |certs: &[serde_json::Value]| -> HashMap<String, String> {
        let mut m = HashMap::new();
        for e in certs.iter().flat_map(|c| c["trusted_externs"].as_array().cloned().unwrap_or_default()) {
            if let Some(ev) = e["evidence"].as_str() {
                m.insert(review::extern_name(&e).to_string(), ev.to_string());
            }
        }
        m
    };
    let (oev, nev) = (evidence(&old), evidence(&new));
    let mut ekeys: Vec<&String> = nev.keys().collect();
    ekeys.sort();
    for k in ekeys {
        let (Some(a), b) = (oev.get(k), &nev[k]) else { continue };
        if a.starts_with("tested") && !b.starts_with("tested") {
            changes.push(json!({"kind": "extern_evidence_lowered", "name": k, "from": a, "to": b, "fails": true}));
        }
    }
    for k in nev.iter().filter(|(k, v)| v.starts_with("failed") && !oev.contains_key(*k)).map(|x| x.0) {
        changes.push(json!({"kind": "extern_test_failed", "name": k, "to": nev[k], "fails": true}));
    }
    let failing = changes.iter().filter(|c| c["fails"] == true).count();
    if as_json {
        println!("{}", serde_json::to_string_pretty(&json!({"ok": failing == 0, "changes": changes})).unwrap());
    } else {
        for c in &changes {
            let mark = if c["fails"] == true { "error[K0603]" } else { "note" };
            let detail = match (c.get("from"), c.get("to")) {
                (Some(f), Some(t)) => format!(" ({} -> {})", f.as_str().unwrap_or(""), t.as_str().unwrap_or("")),
                (Some(f), None) => format!(" (was {})", f.as_str().unwrap_or("")),
                (None, Some(t)) => format!(" ({})", t.as_str().unwrap_or("")),
                _ => String::new(),
            };
            eprintln!("{mark}: {} {}{detail}", c["kind"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""));
        }
        eprintln!(
            "{}",
            if failing == 0 { "assurance kept".to_string() } else { format!("assurance lowered: {failing} change(s) need review") }
        );
    }
    if failing == 0 {
        0
    } else {
        1
    }
}

fn fnv1a(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

// ---------------------------------------------------------------- modules

fn fail(msg: impl std::fmt::Display) -> i32 {
    eprintln!("kei: {msg}");
    1
}

fn current_module() -> Result<(PathBuf, modsys::ModFile), String> {
    match modsys::find_module(Path::new("."))? {
        Some(m) => Ok(m),
        None => Err("no kei.mod found in this directory or any parent; run `kei mod init <module-path>`".into()),
    }
}

fn write_mod(root: &Path, m: &modsys::ModFile) -> Result<(), String> {
    std::fs::write(root.join("kei.mod"), m.render()).map_err(|e| e.to_string())
}

fn valid_module_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.starts_with('.')
        && !p.starts_with("std")
        && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_./~".contains(c))
        && !p.contains("..")
}

fn cmd_new(dir: Option<&str>) -> i32 {
    let dir = match dir {
        Some(d) => d,
        None => return fail("usage: kei new <dir>"),
    };
    let p = Path::new(dir);
    if p.exists() && std::fs::read_dir(p).map(|mut r| r.next().is_some()).unwrap_or(false) {
        return fail(format!("{dir} already exists and is not empty"));
    }
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "app".into());
    if let Err(e) = std::fs::create_dir_all(p) {
        return fail(e);
    }
    let m = modsys::ModFile { module: name.clone(), kei: "0.1".into(), ..Default::default() };
    let main = r#"import "std/math"

// Every function is proved by the SMT solver before it is compiled.
fn distance(a: Int, b: Int) -> Int
    requires -1000000000 <= a && a <= 1000000000
    requires -1000000000 <= b && b <= 1000000000
    ensures result >= 0
{
    return math.abs(a - b)
}

fn main(io: Io) {
    println(io, "hello, kei")
    println(io, distance(3, 10))
}
"#;
    if let Err(e) = write_mod(p, &m).and_then(|_| std::fs::write(p.join("main.kei"), main).map_err(|e| e.to_string())) {
        return fail(e);
    }
    eprintln!("created module `{name}` in {dir}\n  cd {dir} && kei run");
    0
}

fn cmd_mod(args: &[String]) -> i32 {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "init" => {
            let path = match args.get(1) {
                Some(p) => p.clone(),
                None => return fail("usage: kei mod init <module-path>   (e.g. github.com/you/project)"),
            };
            if !valid_module_path(&path) {
                return fail(format!("invalid module path `{path}`"));
            }
            if Path::new("kei.mod").exists() {
                return fail("kei.mod already exists");
            }
            let m = modsys::ModFile { module: path.clone(), kei: "0.1".into(), ..Default::default() };
            match write_mod(Path::new("."), &m) {
                Ok(_) => {
                    eprintln!("kei: created kei.mod for module {path}");
                    0
                }
                Err(e) => fail(e),
            }
        }
        "tidy" => cmd_tidy(),
        "download" => {
            let (root, m) = match current_module() {
                Ok(x) => x,
                Err(e) => return fail(e),
            };
            match modsys::build_list(&root, &m, true, true) {
                Ok(bl) => {
                    for (k, (v, d)) in &bl.modules {
                        eprintln!("  {k} {v} -> {}", d.display());
                    }
                    0
                }
                Err(e) => fail(e),
            }
        }
        "verify" => {
            let (root, m) = match current_module() {
                Ok(x) => x,
                Err(e) => return fail(e),
            };
            let sums = modsys::read_sum(&root);
            let bl = match modsys::build_list(&root, &m, false, false) {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            let mut bad = 0;
            for (k, (v, d)) in &bl.modules {
                if m.replace.contains_key(k) {
                    eprintln!("  {k}: replaced by {} (not verified)", d.display());
                    continue;
                }
                let h = modsys::hash_dir(d);
                match sums.get(&(k.clone(), v.clone())) {
                    Some(s) if *s == h => eprintln!("  {k} {v}: ok"),
                    _ => {
                        eprintln!("  {k} {v}: MODIFIED");
                        bad += 1;
                    }
                }
            }
            if bad == 0 {
                eprintln!("all modules verified");
                0
            } else {
                1
            }
        }
        "graph" => {
            let (root, m) = match current_module() {
                Ok(x) => x,
                Err(e) => return fail(e),
            };
            for (k, v) in &m.require {
                println!("{} {k}@{v}", m.module);
            }
            if let Ok(bl) = modsys::build_list(&root, &m, false, false) {
                for (k, (v, d)) in &bl.modules {
                    if let Ok(t) = std::fs::read_to_string(d.join("kei.mod")) {
                        if let Ok(dm) = modsys::ModFile::parse(&t) {
                            for (dk, dv) in dm.require {
                                println!("{k}@{v} {dk}@{dv}");
                            }
                        }
                    }
                }
            }
            0
        }
        _ => fail("usage: kei mod <init|tidy|download|verify|graph>"),
    }
}

fn cmd_get(args: &[String]) -> i32 {
    let spec = match args.first() {
        Some(s) => s.clone(),
        None => return fail("usage: kei get <module>[@version]"),
    };
    let (root, mut m) = match current_module() {
        Ok(x) => x,
        Err(e) => return fail(e),
    };
    let (module, want) = match spec.split_once('@') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (spec.clone(), "latest".to_string()),
    };
    if !valid_module_path(&module) {
        return fail(format!("invalid module path `{module}`"));
    }
    let version = if m.replace.contains_key(&module) {
        m.require.get(&module).cloned().unwrap_or_else(|| "v0.0.0".into())
    } else {
        match modsys::resolve_version(&module, &want) {
            Ok(v) => v,
            Err(e) => return fail(e),
        }
    };
    if !m.replace.contains_key(&module) {
        if let Err(e) = modsys::download(&module, &version) {
            return fail(e);
        }
    }
    let old = m.require.insert(module.clone(), version.clone());
    if let Err(e) = write_mod(&root, &m) {
        return fail(e);
    }
    if let Err(e) = modsys::build_list(&root, &m, true, true) {
        return fail(e);
    }
    match old {
        Some(o) if o != version => {
            let verb = if modsys::semver_key(&version) >= modsys::semver_key(&o) { "upgraded" } else { "downgraded" };
            eprintln!("kei: {verb} {module} {o} => {version}")
        }
        Some(_) => eprintln!("kei: {module} {version} (unchanged)"),
        None => eprintln!("kei: added {module} {version}"),
    }
    0
}

fn cmd_tidy() -> i32 {
    let (root, mut m) = match current_module() {
        Ok(x) => x,
        Err(e) => return fail(e),
    };
    let imports = loader::scan_imports(&root);
    let mut needed: Vec<String> = Vec::new();
    for (imp, file, _) in &imports {
        if imp == "std" || imp.starts_with("std/") || imp == &m.module || imp.starts_with(&format!("{}/", m.module)) {
            continue;
        }
        let known: Vec<String> = m.require.keys().chain(m.replace.keys()).cloned().collect();
        match modsys::module_of_import(imp, known.iter()) {
            Some(md) => {
                if !needed.contains(&md) {
                    needed.push(md);
                }
            }
            None => return fail(format!("{file}: cannot determine the module for import \"{imp}\"; use `kei get <module>`")),
        }
    }
    let mut changed = Vec::new();
    for md in &needed {
        if !m.require.contains_key(md) {
            let v = if m.replace.contains_key(md) {
                "v0.0.0".to_string()
            } else {
                match modsys::resolve_version(md, "latest") {
                    Ok(v) => v,
                    Err(e) => return fail(e),
                }
            };
            changed.push(format!("added {md} {v}"));
            m.require.insert(md.clone(), v);
        }
    }
    let unused: Vec<String> = m.require.keys().filter(|k| !needed.contains(k)).cloned().collect();
    for k in unused {
        m.require.remove(&k);
        changed.push(format!("removed {k}"));
    }
    if let Err(e) = write_mod(&root, &m) {
        return fail(e);
    }
    if let Err(e) = modsys::build_list(&root, &m, true, true) {
        return fail(e);
    }
    for c in &changed {
        eprintln!("kei: {c}");
    }
    if changed.is_empty() {
        eprintln!("kei: kei.mod is tidy");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ast::ExprKind;

    /// Roadmap V9: the harness tests each extern's contract against its C
    /// implementation, so a contract that the C code breaks fails.
    #[test]
    fn a_false_extern_contract_fails_its_test() {
        let dir = std::env::temp_dir().join(format!("kei-v9-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.kei");
        std::fs::write(&file, "import \"std/crypto\"\n\nfn main(io: Io) {\n    println(io, len(crypto.sha256(\"abc\")))\n}\n").unwrap();
        let o = Opts { n: 100, ..Default::default() };
        let mut c = front(file.to_str().unwrap(), &o).unwrap_or_else(|_| panic!("front"));
        let ok = run_tests(None, &c.prog, &o, &HashMap::new()).unwrap();
        let row = |res: &[serde_json::Value]| {
            res.iter().find(|v| v["kind"] == "extern" && v["fn"] == "std/crypto.crypto_sha256").cloned().expect("a test of the extern")
        };
        assert_eq!(row(&ok)["status"], "pass");
        // claim 31 bytes where SHA-256 gives 32
        let f = c.prog.fns.iter_mut().find(|f| f.name == "std/crypto.crypto_sha256").unwrap();
        let ExprKind::Binary(_, _, rhs) = &mut f.ensures[0].kind else { panic!("{:?}", f.ensures) };
        rhs.kind = ExprKind::Int(31);
        let bad = run_tests(None, &c.prog, &o, &HashMap::new()).unwrap();
        assert_eq!(row(&bad)["status"], "fail", "{bad:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only real wrappers are tested with their capabilities: a user
    /// function whose C name looks like one is not run.
    #[test]
    fn a_lookalike_of_an_extern_test_is_not_run() {
        let dir = std::env::temp_dir().join(format!("kei-v9-lookalike-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.kei");
        std::fs::write(
            &file,
            "fn log_x40_extern(io: Io, n: Int) -> Int {\n    println(io, n)\n    return n\n}\n\nfn main(io: Io) {\n    let x = log_x40_extern(io, 1)\n}\n",
        )
        .unwrap();
        let o = Opts { n: 10, ..Default::default() };
        let c = front(file.to_str().unwrap(), &o).unwrap_or_else(|_| panic!("front"));
        let res = run_tests(None, &c.prog, &o, &HashMap::new()).unwrap();
        assert!(res.iter().all(|v| v["fn"] != "log_x40_extern"), "{res:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
