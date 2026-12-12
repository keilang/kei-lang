mod ast;
mod codegen;
mod diag;
mod lexer;
mod parser;
mod typeck;
mod verify;

use ast::{FnKind, Program};
use diag::Diag;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const USAGE: &str = "kei - verifiable single-binary language (prototype)

usage:
  kei check  <file.kei> [--json]                 parse and type-check
  kei verify <file.kei> [--json] [--timeout MS]  prove contracts with the SMT solver
  kei test   <file.kei> [--json] [-n N] [--seed S]
                                                 property-based tests generated from contracts
  kei build  <file.kei> [-o OUT] [--no-verify] [--allow-tested] [--target TRIPLE] [--emit-c]
                                                 verify, then compile to a static native binary
  kei run    <file.kei> [build flags]            build and run
  kei cert   <file.kei>                          verification certificate (proof + tests) as JSON
  kei explain <CODE>                             explain a diagnostic code

environment: KEI_Z3 (solver path), KEI_CC (C compiler command)";

struct Opts {
    json: bool,
    timeout: u64,
    out: Option<String>,
    no_verify: bool,
    allow_tested: bool,
    target: Option<String>,
    emit_c: bool,
    n: u64,
    seed: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{USAGE}");
        return;
    }
    let cmd = args[0].as_str();
    if cmd == "explain" {
        let code = args.get(1).map(|s| s.as_str()).unwrap_or("");
        match diag::explain(code) {
            Some(t) => println!("{code}: {t}"),
            None => {
                eprintln!("unknown code `{code}`");
                exit(2);
            }
        }
        return;
    }
    let mut file = None;
    let mut o = Opts { json: false, timeout: 10000, out: None, no_verify: false, allow_tested: false, target: None, emit_c: false, n: 1000, seed: 42 };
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
            "--timeout" => o.timeout = val().parse().unwrap_or(10000),
            "-o" => o.out = Some(val()),
            "--no-verify" => o.no_verify = true,
            "--allow-tested" => o.allow_tested = true,
            "--target" => o.target = Some(val()),
            "--emit-c" => o.emit_c = true,
            "-n" => o.n = val().parse().unwrap_or(1000),
            "--seed" => o.seed = val().parse().unwrap_or(42),
            _ if a.starts_with('-') => {
                eprintln!("unknown flag {a}\n\n{USAGE}");
                exit(2);
            }
            _ => file = Some(a.to_string()),
        }
        i += 1;
    }
    let file = file.unwrap_or_else(|| {
        eprintln!("{USAGE}");
        exit(2)
    });
    let code = match cmd {
        "check" => cmd_check(&file, &o),
        "verify" => cmd_verify(&file, &o),
        "test" => cmd_test(&file, &o),
        "build" => cmd_build(&file, &o, false),
        "run" => cmd_build(&file, &o, true),
        "cert" => cmd_cert(&file, &o),
        _ => {
            eprintln!("unknown command `{cmd}`\n\n{USAGE}");
            2
        }
    };
    exit(code);
}

fn emit(diags: &mut [Diag], file: &str, json: bool, extra: serde_json::Value) {
    for d in diags.iter_mut() {
        d.file = file.to_string();
    }
    if json {
        let mut v = json!({ "file": file, "diagnostics": diags });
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

/// Parse + type-check. Returns the program or prints diagnostics.
fn front(file: &str, o: &Opts) -> Result<Program, i32> {
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!("cannot read {file}: {e}");
        exit(2)
    });
    let toks = match lexer::lex(&src) {
        Ok(t) => t,
        Err(d) => {
            emit(&mut [d], file, o.json, json!({}));
            return Err(1);
        }
    };
    let prog = match parser::Parser::new(toks).program() {
        Ok(p) => p,
        Err(d) => {
            emit(&mut [d], file, o.json, json!({}));
            return Err(1);
        }
    };
    let mut diags = typeck::check(&prog);
    if !diags.is_empty() {
        emit(&mut diags, file, o.json, json!({}));
        return Err(1);
    }
    Ok(prog)
}

fn cmd_check(file: &str, o: &Opts) -> i32 {
    match front(file, o) {
        Ok(_) => {
            if o.json {
                emit(&mut [], file, true, json!({"ok": true}));
            } else {
                eprintln!("{file}: ok");
            }
            0
        }
        Err(c) => c,
    }
}

fn functions_proved(out: &verify::Outcome) -> bool {
    out.reports.iter().filter(|r| r.kind == "function").all(|r| r.status == verify::Status::Proved)
}

fn cmd_verify(file: &str, o: &Opts) -> i32 {
    let prog = match front(file, o) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let mut out = verify::verify(&prog, o.timeout);
    let ok = functions_proved(&out) && !out.diags.iter().any(|d| d.code == "K0303");
    let reports = out.reports.clone();
    emit(&mut out.diags, file, o.json, json!({ "functions": reports, "ok": ok }));
    if !o.json {
        for r in &reports {
            let mark = match (&r.status, r.kind) {
                (verify::Status::Proved, _) => "proved  ",
                (_, "property") => "unproven",
                (verify::Status::Failed, _) => "FAILED  ",
                (verify::Status::Unknown, _) => "UNKNOWN ",
            };
            eprintln!("  {mark} {} `{}` ({}/{} obligations)", r.kind, r.name, r.proved, r.obligations);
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

fn work_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("kei-{}", std::process::id()));
    std::fs::create_dir_all(&d).ok();
    d
}

fn which(cmd: &str) -> bool {
    Command::new("sh").arg("-c").arg(format!("command -v {cmd} >/dev/null 2>&1")).status().map(|s| s.success()).unwrap_or(false)
}

/// Compile C to a native executable. Prefers `zig cc` (static musl, easy
/// cross-compilation); falls back to `cc -static`.
fn compile_c(c_path: &Path, out: &Path, target: Option<&str>, opt: &str) -> Result<(), String> {
    let mut cmd;
    if let Ok(cc) = std::env::var("KEI_CC") {
        let mut parts = cc.split_whitespace();
        cmd = Command::new(parts.next().unwrap());
        cmd.args(parts);
        if let Some(t) = target {
            cmd.arg("-target").arg(t);
        }
    } else if which("zig") {
        cmd = Command::new("zig");
        cmd.arg("cc");
        cmd.arg("-target").arg(target.unwrap_or("x86_64-linux-musl"));
    } else {
        if target.is_some() {
            return Err("--target requires zig (install with `pip install ziglang`)".into());
        }
        cmd = Command::new("cc");
        cmd.arg("-static");
    }
    cmd.args(opt.split_whitespace()).arg("-fwrapv").arg("-w").arg("-o").arg(out).arg(c_path);
    let res = cmd.output().map_err(|e| format!("cannot run C compiler: {e}"))?;
    if !res.status.success() {
        return Err(String::from_utf8_lossy(&res.stderr).into_owned());
    }
    Ok(())
}

fn cmd_build(file: &str, o: &Opts, run: bool) -> i32 {
    let prog = match front(file, o) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let mut mode = codegen::Mode::Checked;
    if !o.no_verify {
        let mut out = verify::verify(&prog, o.timeout);
        let proved = functions_proved(&out);
        if proved {
            mode = codegen::Mode::Trusted;
            // property warnings are informational
            let mut warn: Vec<Diag> = out.diags.drain(..).filter(|d| d.severity == "warning").collect();
            if !warn.is_empty() && !o.json {
                emit(&mut warn, file, false, json!({}));
            }
        } else if o.allow_tested {
            // fall back: keep runtime checks, require PBT to pass
            let results = run_tests(&prog, o);
            let failed = match &results {
                Ok(r) => r.iter().any(|x| x["status"] != "pass"),
                Err(_) => true,
            };
            if failed {
                emit(&mut out.diags, file, o.json, json!({}));
                eprintln!("build refused: unproven functions also failed property-based tests");
                return 1;
            }
            if !o.json {
                eprintln!("note: some contracts are unproven; they passed property-based tests and remain checked at run time");
            }
        } else {
            emit(&mut out.diags, file, o.json, json!({}));
            eprintln!("build refused: verification failed (use --allow-tested to accept test-only evidence, or --no-verify)");
            return 1;
        }
    }
    let mut cg = codegen::Cg::new(&prog, mode);
    cg.program();
    cg.c_main();
    let c = cg.finish();
    let stem = Path::new(file).file_stem().unwrap().to_string_lossy().to_string();
    let out_path = PathBuf::from(o.out.clone().unwrap_or_else(|| stem.clone()));
    let c_path = if o.emit_c { PathBuf::from(format!("{}.c", out_path.display())) } else { work_dir().join(format!("{stem}.c")) };
    std::fs::write(&c_path, c).expect("write C");
    if let Err(e) = compile_c(&c_path, &out_path, o.target.as_deref(), "-O2 -s") {
        let mut d = [Diag::error("K0501", Default::default(), format!("C compiler failed:\n{e}"))];
        emit(&mut d, file, o.json, json!({}));
        return 1;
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
        let p = if out_path.is_absolute() || out_path.components().count() > 1 { out_path.clone() } else { PathBuf::from(".").join(&out_path) };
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

fn run_tests(prog: &Program, o: &Opts) -> Result<Vec<serde_json::Value>, String> {
    let mut seeds = HashMap::new();
    for f in codegen::testable(prog) {
        let n = f.params.len();
        if n > 0 {
            seeds.insert(f.name.clone(), verify::smt_seeds(prog, f, &seed_targets(n, o.seed)));
        }
    }
    let mut cg = codegen::Cg::new(prog, codegen::Mode::Checked);
    cg.program();
    let mut c = cg.finish();
    c.push_str(&codegen::harness(prog, &seeds, o.n, o.seed));
    let dir = work_dir();
    let c_path = dir.join("harness.c");
    let exe = dir.join("harness");
    std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
    compile_c(&c_path, &exe, None, "-O1")?;
    let out = Command::new(&exe).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut res = Vec::new();
    for line in text.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            res.push(v);
        }
    }
    for v in res.iter_mut() {
        let name = v["fn"].as_str().unwrap_or("").to_string();
        if let Some(f) = prog.find_fn(&name) {
            v["kind"] = json!(if f.kind == FnKind::Property { "property" } else { "function" });
            v["smt_seeds"] = json!(seeds.get(&name).map(|s| s.len()).unwrap_or(0));
            if let Some(inp) = v["input"].as_array() {
                let named: serde_json::Map<String, serde_json::Value> =
                    f.params.iter().zip(inp).map(|(p, x)| (p.name.clone(), x.clone())).collect();
                v["input"] = json!(named);
            }
        }
    }
    Ok(res)
}

fn cmd_test(file: &str, o: &Opts) -> i32 {
    let prog = match front(file, o) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let res = match run_tests(&prog, o) {
        Ok(r) => r,
        Err(e) => {
            let mut d = [Diag::error("K0501", Default::default(), e)];
            emit(&mut d, file, o.json, json!({}));
            return 1;
        }
    };
    let ok = res.iter().all(|v| v["status"] == "pass");
    if o.json {
        println!("{}", serde_json::to_string_pretty(&json!({"file": file, "seed": o.seed, "results": res, "ok": ok})).unwrap());
    } else {
        for v in &res {
            match v["status"].as_str().unwrap_or("") {
                "pass" => eprintln!("  pass    {} `{}` ({} cases, {} discarded, {} SMT seeds)", v["kind"].as_str().unwrap_or(""), v["fn"].as_str().unwrap_or(""), v["tests"], v["discarded"], v["smt_seeds"]),
                "gave_up" => eprintln!("  GAVE UP {} `{}`: precondition too strict ({} cases, {} discarded)", v["kind"].as_str().unwrap_or(""), v["fn"].as_str().unwrap_or(""), v["tests"], v["discarded"]),
                _ => eprintln!(
                    "{file}:{}: error[K0401]: property-based test failed for `{}`: {}\n  minimal input: {}\n  reproduce: kei test {file} --seed {}",
                    v["line"], v["fn"].as_str().unwrap_or(""), v["message"].as_str().unwrap_or(""), v["input"], o.seed
                ),
            }
        }
        eprintln!("{}", if ok { "all property-based tests passed" } else { "property-based tests failed" });
    }
    if ok {
        0
    } else {
        1
    }
}

fn cmd_cert(file: &str, o: &Opts) -> i32 {
    let prog = match front(file, o) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let src = std::fs::read(file).unwrap_or_default();
    let mut out = verify::verify(&prog, o.timeout);
    for d in out.diags.iter_mut() {
        d.file = file.to_string();
    }
    let tests = run_tests(&prog, o).unwrap_or_default();
    let mut entries = Vec::new();
    let mut ok = true;
    for f in &prog.fns {
        let rep = out.reports.iter().find(|r| r.name == f.name);
        let t = tests.iter().find(|v| v["fn"] == f.name.as_str());
        let proved = rep.map(|r| r.status == verify::Status::Proved).unwrap_or(false);
        let tested = t.map(|v| v["status"] == "pass");
        let level = match (proved, tested) {
            (true, Some(true)) => "proved+tested",
            (true, _) => "proved",
            (false, Some(true)) => "tested",
            _ => "failed",
        };
        if level == "failed" || (f.kind == FnKind::Function && !proved && tested != Some(true)) {
            ok = false;
        }
        entries.push(json!({
            "name": f.name,
            "kind": if f.kind == FnKind::Property { "property" } else { "function" },
            "level": level,
            "proof": rep,
            "test": t,
            "contract": {
                "requires": f.requires.len(),
                "ensures": f.ensures.len(),
            },
        }));
    }
    let cert = json!({
        "kei_cert_version": 1,
        "file": file,
        "source_hash_fnv1a64": format!("{:016x}", fnv1a(&src)),
        "solver": verify::z3_path(),
        "test_seed": o.seed,
        "test_iterations": o.n,
        "trusted_base": ["kei compiler (this version)", "SMT solver", "C compiler", "kei runtime (println)"],
        "assumed": [],
        "functions": entries,
        "diagnostics": out.diags,
        "ok": ok,
    });
    println!("{}", serde_json::to_string_pretty(&cert).unwrap());
    if ok {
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
