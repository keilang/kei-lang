//! Roadmap R6a: the C code generator written in Kei (compiler/gen) must
//! produce exactly the C of the Rust code generator. `kei __c [--trusted]
//! PATH` writes the C program that `kei build` makes from PATH, in checked
//! or trusted mode, with src/codegen.rs; `kei __c [--trusted] --kei PATH`
//! writes the one compiler/gen makes. They are compared on every program of
//! the repository, in both modes.

use std::path::{Path, PathBuf};
use std::process::Command;

fn c_program(root: &Path, path: &str, trusted: bool, port: bool) -> Option<String> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kei"));
    cmd.current_dir(root).arg("__c");
    if trusted {
        cmd.arg("--trusted");
    }
    if port {
        cmd.arg("--kei");
    }
    let out = cmd.arg(path).output().expect("run kei");
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn kei_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') {
                kei_files(&p, out);
            }
        } else if name.ends_with(".kei") {
            out.push(p);
        }
    }
}

/// Every program of the repository: each file with a `main`, and each
/// directory holding one (a package).
fn programs(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mains: Vec<PathBuf> =
        files.into_iter().filter(|f| std::fs::read_to_string(f).unwrap_or_default().lines().any(|l| l.starts_with("fn main"))).collect();
    let mut dirs: Vec<PathBuf> = mains.iter().map(|f| f.parent().unwrap().to_path_buf()).collect();
    dirs.sort();
    dirs.dedup();
    let rel = |p: &Path| p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
    dirs.iter().chain(mains.iter()).map(|p| rel(p)).collect()
}

#[test]
fn kei_code_generator_writes_the_same_c() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let jobs: Vec<(String, bool)> = programs(root).into_iter().flat_map(|p| [(p.clone(), false), (p, true)]).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((p, trusted)) = jobs.get(i) else { break };
                // a directory that is not one program, or a program with errors
                let Some(want) = c_program(root, p, *trusted, false) else { continue };
                let got = c_program(root, p, *trusted, true);
                results.lock().unwrap().push((p.clone(), *trusted, got.as_deref() == Some(want.as_str())));
            });
        }
    });
    let results = results.into_inner().unwrap();
    let same = results.iter().filter(|r| r.2).count();
    let mut differ: Vec<String> =
        results.iter().filter(|r| !r.2).map(|r| format!("{}{}", r.0, if r.1 { " (trusted)" } else { "" })).collect();
    differ.sort();
    eprintln!("{same} programs with the same C; different: {}", differ.join(", "));
    // every program: the Kei generator replaces the Rust one (roadmap R6a)
    assert!(differ.is_empty(), "programs whose C differs: {}", differ.join(", "));
    assert!(same >= 450, "only {same} programs compared");
}
