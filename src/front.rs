//! The front end the `kei` command uses: the Kei front end in compiler/
//! (ADR 0001), or the Rust one (stage0) with `KEI_STAGE0=1`.
//!
//! The Kei front end is the program compiler/keifront. Its sources are
//! embedded in this executable; on first use they are written to the cache
//! and built with the stage0 pipeline. The build erases run-time checks
//! without re-proving: the embedded sources are exactly the ones CI verifies
//! in strict mode (and `cargo test` checks the list is complete).

use crate::ast::Program;
use crate::diag::{Diag, Span};
use crate::{astparse, codegen, loader, names, typeck};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The packages keifront needs, relative to compiler/.
pub const SOURCES: &[(&str, &str)] = &[
    ("kei.mod", include_str!("../compiler/kei.mod")),
    ("lex/lex.kei", include_str!("../compiler/lex/lex.kei")),
    ("parse/parse.kei", include_str!("../compiler/parse/parse.kei")),
    ("stdlib/stdlib.kei", include_str!("../compiler/stdlib/stdlib.kei")),
    ("load/load.kei", include_str!("../compiler/load/load.kei")),
    ("mono/mono.kei", include_str!("../compiler/mono/mono.kei")),
    ("mono/eq.kei", include_str!("../compiler/mono/eq.kei")),
    ("mono/ord.kei", include_str!("../compiler/mono/ord.kei")),
    ("mono/zero.kei", include_str!("../compiler/mono/zero.kei")),
    ("mono/defun.kei", include_str!("../compiler/mono/defun.kei")),
    ("check/check.kei", include_str!("../compiler/check/check.kei")),
    ("fmt/fmt.kei", include_str!("../compiler/fmt/fmt.kei")),
    ("doc/doc.kei", include_str!("../compiler/doc/doc.kei")),
    ("verify/verify.kei", include_str!("../compiler/verify/verify.kei")),
    ("verify/smt.kei", include_str!("../compiler/verify/smt.kei")),
    ("verify/prove.kei", include_str!("../compiler/verify/prove.kei")),
    ("verify/model.kei", include_str!("../compiler/verify/model.kei")),
    ("verify/lean.kei", include_str!("../compiler/verify/lean.kei")),
    ("keifront/main.kei", include_str!("../compiler/keifront/main.kei")),
];

pub type Loaded = (Program, Vec<String>);
pub type Failed = (Vec<Diag>, Vec<String>);

pub fn stage0() -> bool {
    std::env::var("KEI_STAGE0").map(|v| !v.is_empty() && v != "0").unwrap_or(false)
}

/// Load, link and type-check `path`.
pub fn load_checked(path: &str) -> Result<Loaded, Failed> {
    if stage0() {
        return load_stage0(path);
    }
    let bin = keifront().map_err(|e| (vec![Diag::error("K0501", Span::default(), e)], vec![]))?;
    let mut cmd = front_command(&bin, path, &[])?;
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
pub fn kei_vcs(path: &str, mode: &str) -> Result<String, String> {
    match mode {
        "smt" => run_front(path, &["--smt"]),
        "verdicts" => kei_prove(path, 10_000, None),
        _ => run_front(path, &["--vcs"]),
    }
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

/// The verdict of compiler/verify on each function of `path` (only those
/// named in `only`, when given) and its diagnostics, in the format of `kei
/// __vcs --verdicts`: it runs z3 itself (`keifront --prove Z3`) with a limit
/// of `timeout_ms` for each query, in one process per core, each proving
/// every n-th function (`--part T N`); the verdicts come in program order.
pub fn kei_prove(path: &str, timeout_ms: u64, only: Option<&[String]>) -> Result<String, String> {
    let z3 = crate::verify::z3_path();
    let timeout = timeout_ms.to_string();
    // the names go in a file: a command line has a length limit
    let list = match only {
        Some(names) => {
            let f = std::env::temp_dir().join(format!(
                "kei-only-{}-{}",
                std::process::id(),
                ONLY_FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::write(&f, names.join("\n")).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
            Some(f)
        }
        None => None,
    };
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 64);
    let parts: Vec<Result<String, String>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..n)
            .map(|t| {
                let (t, n) = (t.to_string(), n.to_string());
                let (z3, timeout, list) = (&z3, &timeout, &list);
                s.spawn(move || {
                    let mut args = vec!["--prove", z3, "--part", &t, &n, "--timeout", timeout];
                    if let Some(f) = list {
                        args.push("--only");
                        args.push(f.to_str().unwrap_or_default());
                    }
                    run_front(path, &args)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a prover thread panicked".into()))).collect()
    });
    if let Some(f) = &list {
        let _ = std::fs::remove_file(f);
    }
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

/// Numbers the files of `--only` lists, which several threads may write.
static ONLY_FILES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn load_stage0(path: &str) -> Result<Loaded, Failed> {
    let l = loader::load(Path::new(path))?;
    let diags = typeck::check(&l.prog);
    if !diags.is_empty() {
        return Err((diags, l.files));
    }
    Ok((l.prog, l.files))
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
    let built = build_trusted(&src.join("keifront"), &tmp.join("keifront"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    if std::fs::rename(&built, &bin).is_err() && !bin.exists() {
        return Err(format!("cannot install the Kei front end at {}", bin.display()));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(bin)
}

fn build_trusted(pkg: &Path, out: &Path) -> Result<PathBuf, String> {
    let (mut prog, _) = load_stage0(&pkg.display().to_string()).map_err(|(ds, _)| {
        format!("cannot build the Kei front end: {}", ds.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("; "))
    })?;
    names::rename_program(&mut prog, &mut |_, s| names::c_ident_in_place(s));
    let mut cg = codegen::Cg::new(&prog, codegen::Mode::Trusted);
    cg.set_prune_dead(true);
    cg.program();
    cg.c_main();
    let c = out.with_extension("c");
    std::fs::write(&c, cg.finish()).map_err(|e| format!("cannot write {}: {e}", c.display()))?;
    crate::compile_c(&c, out, None, None, "-O2 -s").map_err(|e| format!("cannot build the Kei front end: {e}"))?;
    Ok(out.to_path_buf())
}
