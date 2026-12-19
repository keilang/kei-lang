//! The front end the `kei` command uses: the Kei front end in compiler/
//! (ADR 0001). The Rust one (stage0) is gone (roadmap R6c, ADR 0070).
//!
//! The Kei front end is the program compiler/keifront. Its sources are
//! embedded in this executable, and so is the C that keifront makes of
//! them (compiler/seed/keifront.c, roadmap R6c). On first use keifront is
//! built from that C; when the sources have changed since the seed was
//! made, the seed's keifront first writes the C of the current sources
//! (it compiles itself, ADR 0070). The build erases run-time checks
//! without re-proving: the embedded sources are exactly the ones CI verifies
//! in strict mode (and `cargo test` checks the list is complete).

use crate::ast::Program;
use crate::diag::{Diag, Span};
use crate::{astparse, loader};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The packages keifront needs, relative to compiler/.
pub const SOURCES: &[(&str, &str)] = &[
    ("kei.mod", include_str!("../compiler/kei.mod")),
    ("lex/lex.kei", include_str!("../compiler/lex/lex.kei")),
    ("parse/parse.kei", include_str!("../compiler/parse/parse.kei")),
    ("stdlib/stdlib.kei", include_str!("../compiler/stdlib/stdlib.kei")),
    ("specdoc/specdoc.kei", include_str!("../compiler/specdoc/specdoc.kei")),
    ("load/load.kei", include_str!("../compiler/load/load.kei")),
    ("mono/mono.kei", include_str!("../compiler/mono/mono.kei")),
    ("mono/eq.kei", include_str!("../compiler/mono/eq.kei")),
    ("mono/ord.kei", include_str!("../compiler/mono/ord.kei")),
    ("mono/zero.kei", include_str!("../compiler/mono/zero.kei")),
    ("mono/defun.kei", include_str!("../compiler/mono/defun.kei")),
    ("check/check.kei", include_str!("../compiler/check/check.kei")),
    ("fmt/fmt.kei", include_str!("../compiler/fmt/fmt.kei")),
    ("doc/doc.kei", include_str!("../compiler/doc/doc.kei")),
    ("genrt/genrt.kei", include_str!("../compiler/genrt/genrt.kei")),
    ("gen/gen.kei", include_str!("../compiler/gen/gen.kei")),
    ("gen/harness.kei", include_str!("../compiler/gen/harness.kei")),
    ("gen/explore.kei", include_str!("../compiler/gen/explore.kei")),
    ("verify/verify.kei", include_str!("../compiler/verify/verify.kei")),
    ("verify/smt.kei", include_str!("../compiler/verify/smt.kei")),
    ("verify/prove.kei", include_str!("../compiler/verify/prove.kei")),
    ("verify/mutate.kei", include_str!("../compiler/verify/mutate.kei")),
    ("verify/candidates.kei", include_str!("../compiler/verify/candidates.kei")),
    ("verify/model.kei", include_str!("../compiler/verify/model.kei")),
    ("verify/seeds.kei", include_str!("../compiler/verify/seeds.kei")),
    ("verify/lean.kei", include_str!("../compiler/verify/lean.kei")),
    ("verify/induct.kei", include_str!("../compiler/verify/induct.kei")),
    ("cli/text.kei", include_str!("../compiler/cli/text.kei")),
    ("cli/diag.kei", include_str!("../compiler/cli/diag.kei")),
    ("cli/fix.kei", include_str!("../compiler/cli/fix.kei")),
    ("cli/explain.kei", include_str!("../compiler/cli/explain.kei")),
    ("cli/json.kei", include_str!("../compiler/cli/json.kei")),
    ("cli/core.kei", include_str!("../compiler/cli/core.kei")),
    ("cli/pretty.kei", include_str!("../compiler/cli/pretty.kei")),
    ("cli/speclock.kei", include_str!("../compiler/cli/speclock.kei")),
    ("cli/cli.kei", include_str!("../compiler/cli/cli.kei")),
    ("cli/modsys.kei", include_str!("../compiler/cli/modsys.kei")),
    ("cli/modcmd.kei", include_str!("../compiler/cli/modcmd.kei")),
    ("cli/vkey.kei", include_str!("../compiler/cli/vkey.kei")),
    ("cli/prover.kei", include_str!("../compiler/cli/prover.kei")),
    ("cli/vcmd.kei", include_str!("../compiler/cli/vcmd.kei")),
    ("cli/tcmd.kei", include_str!("../compiler/cli/tcmd.kei")),
    ("cli/bcmd.kei", include_str!("../compiler/cli/bcmd.kei")),
    ("cli/fixcmd.kei", include_str!("../compiler/cli/fixcmd.kei")),
    ("cli/simcmd.kei", include_str!("../compiler/cli/simcmd.kei")),
    ("cli/speccheck.kei", include_str!("../compiler/cli/speccheck.kei")),
    ("cli/cert.kei", include_str!("../compiler/cli/cert.kei")),
    ("cli/certdiff.kei", include_str!("../compiler/cli/certdiff.kei")),
    ("cli/fmtcmd.kei", include_str!("../compiler/cli/fmtcmd.kei")),
    ("cli/speccmd.kei", include_str!("../compiler/cli/speccmd.kei")),
    ("cli/doccmd.kei", include_str!("../compiler/cli/doccmd.kei")),
    ("cli/review.kei", include_str!("../compiler/cli/review.kei")),
    ("cli/outputs.kei", include_str!("../compiler/cli/outputs.kei")),
    ("cli/mcp.kei", include_str!("../compiler/cli/mcp.kei")),
    ("cli/lsp.kei", include_str!("../compiler/cli/lsp.kei")),
    ("cli/driver.kei", include_str!("../compiler/cli/driver.kei")),
    ("cli/regen.kei", include_str!("../compiler/cli/regen.kei")),
    ("cli/seedcmd.kei", include_str!("../compiler/cli/seedcmd.kei")),
    ("cli/vrest.kei", include_str!("../compiler/cli/vrest.kei")),
    ("cli/lean.kei", include_str!("../compiler/cli/lean.kei")),
    ("cli/infer.kei", include_str!("../compiler/cli/infer.kei")),
    ("cli/protocols.kei", include_str!("../compiler/cli/protocols.kei")),
    ("keifront/main.kei", include_str!("../compiler/keifront/main.kei")),
];

/// The C of keifront, made by keifront from SOURCES (see [`seed_key`]).
/// `KEI_REGEN=1 target/testrun selfhost` writes it again.
pub const SEED: &str = include_str!("../compiler/seed/keifront.c");

/// The first line of a seed made from these sources: when the embedded
/// seed starts with it, it is the C of the current sources.
pub fn seed_header() -> String {
    format!("/* keifront, compiled by itself from compiler/ (sources {}); `kei __seed` writes it */\n", seed_key())
}

/// How keifront is compiled. Its tasks are OS threads, not light tasks
/// (KEI_NO_FIBERS): they wait on child processes (z3, `kei verify`) and on
/// standard input in calls that block the thread, and a light task blocked
/// that way stops every task of its scheduler, so on one CPU `kei lsp`
/// could not answer while it analyzes (ADR 0071, R6d17).
const FRONT_CFLAGS: &str = "-O2 -s -DKEI_NO_FIBERS";

/// A hash of the embedded sources.
fn seed_key() -> String {
    use sha2::{Digest, Sha256};
    // in the order of their paths, as `kei __seed` (compiler/cli/seedcmd.kei)
    // hashes the files of compiler/ that keifront is made of
    let mut sources: Vec<&(&str, &str)> = SOURCES.iter().collect();
    sources.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = Sha256::new();
    for (p, s) in sources {
        h.update(p);
        h.update([0]);
        h.update(s);
        h.update([0]);
    }
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub type Loaded = (Program, Vec<String>);
pub type Failed = (Vec<Diag>, Vec<String>);

/// The C programs are written by src/codegen.rs rather than compiler/gen:
/// with KEI_RUST_CODEGEN=1 (roadmap R6, ADR 0070).
pub fn rust_codegen() -> bool {
    std::env::var("KEI_RUST_CODEGEN").is_ok_and(|v| v == "1")
}

/// Load, link and type-check `path`.
pub fn load_checked(path: &str) -> Result<Loaded, Failed> {
    let bin = keifront().map_err(|e| (vec![Diag::error("K0501", Span::default(), e)], vec![]))?;
    let mut cmd = front_command(&bin, path, &["--core"])?;
    let out = cmd.output().map_err(|e| {
        (vec![Diag::error("K0501", Span::default(), format!("cannot run the Kei front end {}: {e}", bin.display()))], vec![])
    })?;
    let text = String::from_utf8_lossy(&out.stdout);
    if out.status.success() {
        for n in astparse::notes(&text) {
            eprintln!("note: {n}");
        }
        return astparse::core(&text)
            .map_err(|e| (vec![Diag::error("K0501", Span::default(), format!("bad output from the Kei front end: {e}"))], vec![]));
    }
    match astparse::diags(&text) {
        Ok(ds) if !ds.is_empty() => {
            let mut files: Vec<String> = vec![];
            let mut diags = vec![];
            for d in ds {
                let id = files.iter().position(|f| *f == d.file).unwrap_or_else(|| {
                    files.push(d.file.clone());
                    files.len() - 1
                });
                let code: &'static str = Box::leak(d.code.into_boxed_str());
                let mut x = Diag::error(code, Span { line: d.line, col: d.col, file: id as u16 }, d.msg);
                if !d.hint.is_empty() {
                    x = x.with_hint(d.hint);
                }
                if !d.reason.is_empty() {
                    x.reason = Some(d.reason);
                }
                diags.push(x);
            }
            Err((diags, files))
        }
        _ => Err((
            vec![Diag::error(
                "K0501",
                Span::default(),
                format!("the Kei front end failed: {}{}", text.trim(), String::from_utf8_lossy(&out.stderr).trim()),
            )],
            vec![],
        )),
    }
}

/// The commands of `kei` are run by the Rust driver rather than keifront:
/// with KEI_RUST_CLI=1 (roadmap R6d, ADR 0071).
pub fn rust_cli() -> bool {
    std::env::var("KEI_RUST_CLI").is_ok_and(|v| v == "1")
}

/// Run a command of `kei` in keifront (`keifront --cli CMD ARGS... PATH`),
/// which prints what the command prints; the exit status, or the failure
/// to start keifront.
pub fn kei_cli(args: &[&str], path: &str) -> Result<i32, Failed> {
    let mut all = args.to_vec();
    all.push(path);
    kei_cli_args(&all)
}

/// Run `keifront --cli ARGS...` (keifront finds the module and its build
/// list itself, roadmap R6d2).
pub fn kei_cli_args(args: &[&str]) -> Result<i32, Failed> {
    let bin = keifront().map_err(|e| (vec![Diag::error("K0501", Span::default(), e)], vec![]))?;
    let mut cmd = Command::new(&bin);
    cmd.arg("--cli").args(args).env("KEI_FRONT", &bin).env("KEI_Z3", crate::verify::z3_path());
    if let Ok(me) = std::env::current_exe() {
        cmd.env("KEI_BIN", me);
    }
    let st = cmd.status().map_err(|e| {
        (vec![Diag::error("K0501", Span::default(), format!("cannot run the Kei front end {}: {e}", bin.display()))], vec![])
    })?;
    Ok(st.code().unwrap_or(1))
}

/// What `keifront --cli ARGS...` prints on standard output; its standard
/// error goes to ours. The command knows keifront's own path (`KEI_FRONT`)
/// and the solver's (`KEI_Z3`).
/// Run keifront as `kei ARGS...` (roadmap R6e1): its exit status. It is
/// told where this executable is, so that it finds the tools shipped beside
/// it and runs commands again through it.
pub fn kei_main(args: &[&str]) -> Result<i32, Failed> {
    let bin = keifront().map_err(|e| (vec![Diag::error("K0501", Span::default(), e)], vec![]))?;
    let mut cmd = Command::new(&bin);
    cmd.args(args).env("KEI_FRONT", &bin).env("KEI_Z3", crate::verify::z3_path());
    if let Ok(me) = std::env::current_exe() {
        cmd.env("KEI_BIN", me);
    }
    let st = cmd.status().map_err(|e| {
        (vec![Diag::error("K0501", Span::default(), format!("cannot run the Kei front end {}: {e}", bin.display()))], vec![])
    })?;
    Ok(st.code().unwrap_or(1))
}

pub fn kei_cli_output(args: &[String]) -> Result<String, String> {
    let bin = keifront()?;
    let out = Command::new(&bin)
        .arg("--cli")
        .args(args)
        .env("KEI_FRONT", &bin)
        .env("KEI_Z3", crate::verify::z3_path())
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run the Kei front end {}: {e}", bin.display()))?;
    if !out.status.success() {
        return Err(format!("the Kei front end failed ({})", out.status));
    }
    String::from_utf8(out.stdout).map_err(|_| "the Kei front end wrote text that is not UTF-8".to_string())
}

/// keifront with the build list of `path` (`--resolved`, `--dep` pairs), then `mode` and `path`.
fn front_command(bin: &Path, path: &str, mode: &[&str]) -> Result<Command, Failed> {
    let (module, bl) = loader::resolve(Path::new(path))?;
    let mut cmd = Command::new(bin);
    cmd.args(mode);
    if module.is_some() {
        cmd.arg("--resolved");
    }
    for (m, (_, dir)) in &bl.modules {
        cmd.arg("--dep").arg(m).arg(dir);
    }
    cmd.arg(path);
    Ok(cmd)
}

/// The verification conditions compiler/verify generates for `path`
/// (`keifront --vcs`, roadmap R2), in the format of `kei __vcs`; with mode
/// `smt` its solver scripts (`keifront --smt`), with `verdicts` its verdict
/// on each function and its diagnostics (see [`kei_prove`]).
pub fn kei_vcs(path: &str, mode: &str, seed: u64) -> Result<String, String> {
    match mode {
        "smt" => run_front(path, &["--smt", "--seed", &seed.to_string()]),
        "verdicts" => kei_prove(path, 10_000),
        "probes" => run_front(path, &["--probes"]),
        "mutants" => run_front(path, &["--mutants"]),
        _ => run_front(path, &["--vcs"]),
    }
}

/// The C program of `path` made by compiler/gen (roadmap R6), in checked
/// or `trusted` mode.
pub fn kei_c(path: &str, trusted: bool) -> Result<String, String> {
    run_front(path, if trusted { &["--c", "--trusted"] } else { &["--c"] })
}

/// The program of `kei test --simulate` made by compiler/gen (roadmap R6b).
pub fn kei_simulation(path: &str) -> Result<String, String> {
    run_front(path, &["--c", "--simulate"])
}

/// The protocol explorer of `kei check-protocol` made by compiler/gen
/// (roadmap R6b).
pub fn kei_explorer(path: &str) -> Result<String, String> {
    run_front(path, &["--c", "--explore"])
}

/// The C program of the property-based test harness of `path` (roadmap
/// R6b) made by compiler/gen: `iterations` cases per function from `seed`.
/// With `seeds`, a file of inputs to run first (`NAME V1 V2 ...` per line).
/// The loops of the functions in `trace` print their states.
pub fn kei_harness(path: &str, iterations: u64, seed: u64, seeds: Option<&Path>, trace: &[String]) -> Result<String, String> {
    let mut args = vec!["--harness".to_string(), iterations.to_string(), seed.to_string()];
    if let Some(f) = seeds {
        args.extend(["--seeds".to_string(), f.display().to_string()]);
    }
    for t in trace {
        args.extend(["--trace".to_string(), t.clone()]);
    }
    run_front(path, &args.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The output of keifront with `args`, the build list of `path` and `path`.
fn run_front(path: &str, args: &[&str]) -> Result<String, String> {
    let bin = keifront()?;
    let mut cmd = front_command(&bin, path, args).map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))?;
    let out = cmd.output().map_err(|e| format!("cannot run the Kei front end {}: {e}", bin.display()))?;
    if !out.status.success() {
        return Err(format!("{}{}", String::from_utf8_lossy(&out.stdout).trim(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The verdict of compiler/verify on each function of `path` and its
/// diagnostics, in the format of `kei __vcs --verdicts`: it runs z3 itself
/// (`keifront --prove Z3`) with a limit of `timeout_ms` for each query, in
/// one process per core, each proving every n-th function (`--part T N`);
/// the verdicts come in program order.
pub fn kei_prove(path: &str, timeout_ms: u64) -> Result<String, String> {
    let z3 = crate::verify::z3_path();
    let timeout = timeout_ms.to_string();
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 64);
    let parts: Vec<Result<String, String>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n)
            .map(|t| {
                let (t, n) = (t.to_string(), n.to_string());
                let (z3, timeout) = (&z3, &timeout);
                s.spawn(move || run_front(path, &["--prove", z3, "--part", &t, &n, "--timeout", timeout]))
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a prover thread panicked".into()))).collect()
    });
    // each part is its functions' verdicts in order, each one a
    // `(verdict ..)` line and its diagnostic lines
    let mut blocks: Vec<std::collections::VecDeque<String>> = Vec::new();
    for p in parts {
        let mut q = std::collections::VecDeque::new();
        for line in p?.lines() {
            if line.starts_with("(verdict ") || q.is_empty() {
                q.push_back(String::new());
            }
            let b = q.back_mut().unwrap();
            b.push_str(line);
            b.push('\n');
        }
        blocks.push(q);
    }
    let mut o = String::new();
    'all: loop {
        for q in blocks.iter_mut() {
            match q.pop_front() {
                Some(b) => o.push_str(&b),
                None => break 'all,
            }
        }
    }
    Ok(o)
}

/// A keifront process that has loaded a package and proves the functions
/// it is asked for (`keifront --serve`, ADR 0069), with one solver process
/// kept running.
pub struct FrontServer {
    child: std::process::Child,
    input: Option<std::process::ChildStdin>,
    output: std::io::BufReader<std::process::ChildStdout>,
}

impl FrontServer {
    /// Start one for the package at `path`, with a limit of `timeout_ms`
    /// for each query and, when `seed` is not 0, the perturbation of the
    /// stability measurement (`kei verify --stability`).
    pub fn start(path: &str, timeout_ms: u64, seed: u64) -> Result<FrontServer, String> {
        let bin = keifront()?;
        let z3 = crate::verify::z3_path();
        let mut cmd = front_command(&bin, path, &["--serve", &z3, "--timeout", &timeout_ms.to_string()])
            .map_err(|(ds, _)| ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))?;
        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run the Kei front end {}: {e}", bin.display()))?;
        let input = child.stdin.take();
        let output = std::io::BufReader::new(child.stdout.take().ok_or("the Kei front end has no output")?);
        let mut server = FrontServer { child, input, output };
        if seed != 0 {
            server.set_seed(seed)?;
        }
        Ok(server)
    }

    /// Perturb the requests that follow with `seed` (0: none).
    pub fn set_seed(&mut self, seed: u64) -> Result<(), String> {
        self.ask(&format!("?seed\t{seed}")).map(|_| ())
    }

    /// The verdicts on the functions `names`, in the format of
    /// `kei __vcs --verdicts`. An error means the process has ended.
    pub fn prove(&mut self, names: &[String]) -> Result<String, String> {
        self.ask(&names.join("\t"))
    }

    /// The verdicts on contract probes of `kei verify --spec-check`, each
    /// given as `KIND:K:NAME`: a line `(probe STATUS)` for each, in order.
    pub fn probes(&mut self, items: &[String]) -> Result<String, String> {
        self.ask(&format!("?probe\t{}", items.join("\t")))
    }

    /// The answer to one request line, up to its `@@end`.
    pub fn ask(&mut self, request: &str) -> Result<String, String> {
        use std::io::{BufRead, Write};
        let input = self.input.as_mut().ok_or("the Kei front end is stopped")?;
        writeln!(input, "{request}").and_then(|_| input.flush()).map_err(|e| e.to_string())?;
        let mut out = String::new();
        loop {
            let mut line = String::new();
            if self.output.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("the Kei front end ended".into());
            }
            if line == "@@end\n" {
                return Ok(out);
            }
            out.push_str(&line);
        }
    }
}

impl Drop for FrontServer {
    fn drop(&mut self) {
        // the end of its input ends it
        drop(self.input.take());
        let _ = self.child.wait();
    }
}

/// The keifront executable: `$KEI_FRONT`, or the cached build for these
/// embedded sources, built now if missing.
pub fn keifront() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("KEI_FRONT") {
        return Ok(PathBuf::from(p));
    }
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(env!("CARGO_PKG_VERSION"));
    // built for the portable CPU level (ADR 0012); older caches were built
    // for the CPU of the machine that built them
    h.update("cpu=portable");
    for (p, s) in SOURCES {
        h.update(p);
        h.update([0]);
        h.update(s);
        h.update([0]);
    }
    let key: String = h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
    let dir = crate::modsys::kei_home().join("front").join(&key);
    let bin = dir.join(if cfg!(windows) { "keifront.exe" } else { "keifront" });
    if bin.exists() {
        return Ok(bin);
    }
    // Build in a private directory and rename into place, so concurrent
    // first runs never see a half-written executable. The directory is
    // private to this call, not just this process: threads (the unit tests)
    // may build at the same time.
    static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = crate::modsys::kei_home().join("front").join(format!("tmp-{key}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let src = tmp.join("compiler");
    for (p, s) in SOURCES {
        let f = src.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
        std::fs::write(&f, s).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
    }
    let built = bootstrap(&tmp, &src.join("keifront"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    if std::fs::rename(&built, &bin).is_err() && !bin.exists() {
        return Err(format!("cannot install the Kei front end at {}", bin.display()));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(bin)
}

/// Build keifront in `tmp` from the embedded seed: directly when the seed
/// is the C of the current sources (`pkg`), else by a quick build of the
/// seed that writes the C of the current sources.
fn bootstrap(tmp: &Path, pkg: &Path) -> Result<PathBuf, String> {
    let fail = |e: String| format!("cannot build the Kei front end: {e}");
    let out = tmp.join("keifront");
    let c = tmp.join("keifront.c");
    if !SEED.starts_with(&seed_header()) {
        let seed_c = tmp.join("seed.c");
        let seed = tmp.join("seed");
        std::fs::write(&seed_c, SEED).map_err(|e| fail(format!("cannot write {}: {e}", seed_c.display())))?;
        crate::compile_c(&seed_c, &seed, None, None, "-O0").map_err(fail)?;
        let path = pkg.display().to_string();
        let mut cmd = front_command(&seed, &path, &["--c", "--trusted"])
            .map_err(|(ds, _)| fail(ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; ")))?;
        let o = cmd.output().map_err(|e| fail(format!("cannot run {}: {e}", seed.display())))?;
        if !o.status.success() || o.stdout.is_empty() {
            return Err(fail(format!(
                "the seed's front end fails on the current sources: {}{}",
                String::from_utf8_lossy(&o.stdout).trim(),
                String::from_utf8_lossy(&o.stderr).trim()
            )));
        }
        std::fs::write(&c, &o.stdout).map_err(|e| fail(format!("cannot write {}: {e}", c.display())))?;
    } else {
        std::fs::write(&c, SEED).map_err(|e| fail(format!("cannot write {}: {e}", c.display())))?;
    }
    crate::compile_c(&c, &out, None, None, FRONT_CFLAGS).map_err(fail)?;
    Ok(out)
}
