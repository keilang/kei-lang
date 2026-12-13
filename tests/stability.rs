//! Roadmap V1: `kei verify --stability N` proves every function N times under
//! different solver seeds and fact orders and reports results that change.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn proved_functions_are_stable_across_seeds() {
    let (code, out, err) = kei(&["verify", "examples/verified.kei", "--stability", "3", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("json");
    assert_eq!(v["runs"], 3);
    assert_eq!(v["ok"], true);
    let fns = v["functions"].as_array().unwrap();
    assert!(fns.len() >= 3, "{out}");
    for f in fns {
        assert_eq!(f["proved_runs"], 3, "{f}");
        assert_eq!(f["status"], "stable", "{f}");
    }
    let (code, _, err) = kei(&["verify", "examples/verified.kei", "--stability", "2"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("every result was the same in every run"), "{err}");
}

#[test]
fn a_function_that_never_proves_fails_the_measurement() {
    let (code, out, err) = kei(&["verify", "tests/fixed/err2.kei", "--stability", "2", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect("json");
    assert_eq!(v["ok"], false);
    let f = &v["functions"][0];
    assert_eq!(f["name"], "f");
    assert_eq!(f["status"], "failed");
    assert_eq!(f["proved_runs"], 0);
}

/// z3 occasionally crashes on CI runners. A crash says nothing about the
/// code: the function is proved again with a fresh z3, and only a second
/// crash is reported (K0303, with z3's exit status and stderr).
#[cfg(unix)]
#[test]
fn a_crashed_solver_is_retried_once() {
    use std::os::unix::fs::PermissionsExt;
    let real = String::from_utf8(Command::new("sh").args(["-c", "command -v z3"]).output().unwrap().stdout).unwrap();
    let real = real.trim();
    assert!(!real.is_empty(), "z3 on PATH");
    let dir = std::env::temp_dir().join(format!("kei-z3crash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let count = dir.join("count");
    let script = |name: &str, body: String| {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    // the first z3 process dies after reading a little; later ones are real
    let once = script(
        "z3-once",
        format!(
            "#!/bin/sh\nn=$(cat {c} 2>/dev/null || echo 0); echo $((n+1)) > {c}\nif [ \"$n\" = 0 ]; then head -c 50 >/dev/null; echo simulated >&2; exit 139; fi\nexec {real} \"$@\"\n",
            c = count.display()
        ),
    );
    let always = script("z3-always", "#!/bin/sh\nhead -c 50 >/dev/null; echo always-crashes >&2; exit 139\n".into());
    let run = |z3: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(["verify", "tests/fixed/ops.kei"])
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
            .env("KEI_Z3", z3)
            .env("KEI_NO_CACHE", "1")
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (code, err) = run(&once);
    assert_eq!(code, Some(0), "{err}");
    let (code, err) = run(&always);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("K0303") && err.contains("always-crashes"), "{err}");
    std::fs::remove_dir_all(&dir).ok();
}
