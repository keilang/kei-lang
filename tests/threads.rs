//! Roadmap C1a: the task pool behind `scope`. The C harnesses in
//! tests/threads run many tasks on the pool against the real runtime
//! (allocation pools, immortal strings, cancellation, nested waits); where
//! the C compiler has ThreadSanitizer they are built with it, so a data race
//! fails the test.

use std::path::{Path, PathBuf};
use std::process::Command;

fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

/// The runtime of an emitted program, without its `main`, as `base.c`.
fn setup() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("kei-threads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("base");
    let out = Command::new(env!("CARGO_BIN_EXE_kei"))
        .args(["build", "tests/threads/base.kei", "--no-verify", "--emit-c", "-o"])
        .arg(&exe)
        .current_dir(root)
        .output()
        .expect("run kei");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let c = std::fs::read_to_string(dir.join("base.c")).unwrap();
    let body: String = c.lines().filter(|l| !l.starts_with("int main(")).map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join("base.c"), body).unwrap();
    std::fs::copy(root.join("runtime/threads.c"), dir.join("threads.c")).unwrap();
    for f in ["pool.c", "nested.c", "chan.c", "deadlock.c"] {
        std::fs::copy(root.join("tests/threads").join(f), dir.join(f)).unwrap();
    }
    dir
}

fn build_and_run(dir: &Path, src: &str, extra: &[&str]) -> String {
    let exe = dir.join(src.trim_end_matches(".c"));
    // ThreadSanitizer where the compiler has it, a plain build otherwise
    let tsan = Command::new(cc())
        .args(["-O1", "-g", "-w", "-fsanitize=thread", "-o"])
        .arg(&exe)
        .arg(dir.join(src))
        .args(extra)
        .arg("-lpthread")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !tsan {
        let ok = Command::new(cc()).args(["-O2", "-w", "-o"]).arg(&exe).arg(dir.join(src)).args(extra).arg("-lpthread").status().unwrap();
        assert!(ok.success(), "cannot build {src}");
    }
    let out = Command::new(&exe).env("TSAN_OPTIONS", "halt_on_error=1").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success() && !err.contains("ThreadSanitizer"), "{src}: {err}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
#[test]
fn task_pool_runs_cancels_and_nests_without_races() {
    let dir = setup();
    let out = build_and_run(&dir, "pool.c", &[]);
    assert!(out.ends_with("ok\n"), "{out}");
    let out = build_and_run(&dir, "nested.c", &[]);
    assert_eq!(out, "196418\n");
    let out = build_and_run(&dir, "chan.c", &[]);
    assert_eq!(out, "fifo ok\npipeline 6000 6000\nearly stop ok\n");
    // with allocation tracking every buffer a task made is freed
    for src in ["pool.c", "chan.c"] {
        let exe = dir.join(format!("{}_track", src.trim_end_matches(".c")));
        let ok = Command::new(cc())
            .args(["-O2", "-w", "-DKEI_TRACK_ALLOC", "-o"])
            .arg(&exe)
            .arg(dir.join(src))
            .arg("-lpthread")
            .status()
            .unwrap();
        assert!(ok.success());
        let out = Command::new(&exe).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stderr).contains("kei-alloc: live=0"), "{src}: {}", String::from_utf8_lossy(&out.stderr));
    }
    // tasks waiting for each other in a cycle stop the program instead of hanging
    let exe = dir.join("deadlock");
    let ok = Command::new(cc()).args(["-O2", "-w", "-o"]).arg(&exe).arg(dir.join("deadlock.c")).arg("-lpthread").status().unwrap();
    assert!(ok.success());
    let out = Command::new(&exe).output().unwrap();
    assert_eq!(out.status.code(), Some(105), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("kei: deadlock"), "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A program with tasks, emitted by the compiler and built with
/// ThreadSanitizer where the C compiler has it.
#[cfg(unix)]
#[test]
fn emitted_task_programs_have_no_races() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("kei-threads-emit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, path) in [
        ("ok", "tests/scope/ok.kei"),
        ("inject", "tests/scope/inject.kei"),
        ("chan", "tests/chan/ok.kei"),
        ("select", "tests/chan/select.kei"),
    ] {
        let exe = dir.join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(["build", path, "--emit-c", "-o"])
            .arg(&exe)
            .current_dir(root)
            .output()
            .expect("run kei");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let c = dir.join(format!("{name}.c"));
        let src = std::fs::read_to_string(&c).unwrap();
        assert!(src.starts_with("#define KEI_THREADS 1\n"), "{name}: not built for threads");
        let out = build_and_run(&dir, &format!("{name}.c"), &[]);
        assert!(out.contains('\n'), "{name}: {out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
