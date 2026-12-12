//! Roadmap V10: strict mode refuses every escape hatch, and `kei cert --diff`
//! catches lowered assurance between two versions of a package.

use std::path::Path;
use std::process::Command;

fn kei_in(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_kei"));
    c.args(args).current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    let out = c.output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn kei(args: &[&str]) -> (i32, String, String) {
    kei_in(root(), args, &[])
}

#[test]
fn strict_refuses_escape_hatches() {
    for args in [
        &["build", "examples/hello.kei", "--no-verify", "--strict"][..],
        &["build", "examples/tested.kei", "--allow-tested", "--strict"][..],
        &["verify", "examples/verified.kei", "--timeout", "60000", "--strict"][..],
    ] {
        let (code, _, err) = kei(args);
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains("K0601"), "{args:?}: {err}");
    }
    // the environment variable turns strict mode on for every command
    let (code, out, _) = kei_in(root(), &["build", "examples/hello.kei", "--no-verify", "--json"], &[("KEI_STRICT", "1")]);
    assert_eq!(code, 1);
    assert!(out.contains("K0601"), "{out}");
    // a timeout at or below the default is fine
    let (code, _, err) = kei(&["verify", "examples/verified.kei", "--timeout", "5000", "--strict"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn strict_requires_properties_to_be_proved() {
    let (code, _, err) = kei(&["verify", "tests/escape/unproven_property.kei"]);
    assert_eq!(code, 0, "accepted without --strict: {err}");
    let (code, out, _) = kei(&["verify", "tests/escape/unproven_property.kei", "--strict", "--json"]);
    assert_eq!(code, 1);
    assert!(out.contains("K0602"), "{out}");
}

#[test]
fn certificate_records_escapes_and_contract_hashes() {
    let (_, out, _) = kei(&["cert", "tests/escape/diverging.kei"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let esc = v["escapes"].as_array().unwrap();
    assert!(esc.iter().any(|e| e["kind"] == "diverging_loop" && e["name"] == "serve"), "{esc:?}");
    let serve = v["functions"].as_array().unwrap().iter().find(|f| f["name"] == "serve").unwrap();
    assert_eq!(serve["diverges"], true);
    assert_eq!(serve["contract"]["hash"].as_str().unwrap().len(), 16);
}

#[test]
fn cert_diff_reports_lowered_assurance() {
    let tmp = std::env::temp_dir().join(format!("kei-assurance-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let cert = |ver: &str| {
        // run inside each version's directory so both certificates name the package `pkg.kei`
        let (_, out, err) = kei_in(&root().join("tests/escape").join(ver), &["cert", "pkg.kei"], &[]);
        assert!(out.contains("kei_cert_version"), "{err}");
        let f = tmp.join(format!("{ver}.json"));
        std::fs::write(&f, out).unwrap();
        f.display().to_string()
    };
    let (v1, v2) = (cert("v1"), cert("v2"));

    let (code, _, err) = kei(&["cert", "--diff", &v1, &v1]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("assurance kept"));

    let (code, out, _) = kei(&["cert", "--diff", &v1, &v2, "--json"]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let has = |kind: &str, name: &str| {
        v["changes"].as_array().unwrap().iter().any(|c| c["kind"] == kind && c["name"].as_str().unwrap().contains(name))
    };
    assert!(has("level_lowered", "pkg.kei::twice"), "{v}");
    assert!(has("contract_changed", "pkg.kei::clamp"), "{v}");
    assert!(has("escape_added", "unproven_property:twice"), "{v}");
    assert!(has("escape_added", "diverging_loop:spin"), "{v}");
    assert_eq!(v["ok"], false);

    // the reverse direction raises assurance and removes escapes: only notes, but
    // the removed helper counts as a removal
    let (_, out, _) = kei(&["cert", "--diff", &v2, &v1, "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["changes"].as_array().unwrap().iter().any(|c| c["kind"] == "level_raised"), "{v}");
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn verify_cache_is_sound_and_recovers_from_corruption() {
    let tmp = std::env::temp_dir().join(format!("kei-vcache-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let home = tmp.join("home");
    let home_s = home.display().to_string();

    // 1. Cold vs warm `kei verify --json` must match byte-for-byte.
    let (c1, o1, e1) = kei_in(root(), &["verify", "examples/verified.kei", "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(c1, 0, "{e1}");
    let (c2, o2, e2) = kei_in(root(), &["verify", "examples/verified.kei", "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(c2, 0, "{e2}");
    assert_eq!(o1, o2, "warm cached JSON differs from cold JSON");

    // 2. Corrupt every cached entry and verify that `kei` refuses to trust it,
    //    re-verifies cleanly, and produces identical output.
    let vdir = home.join("cache").join("verify");
    let mut corrupted = 0;
    for shard in std::fs::read_dir(&vdir).unwrap().flatten() {
        if shard.path().is_dir() {
            for ent in std::fs::read_dir(shard.path()).unwrap().flatten() {
                std::fs::write(ent.path(), "kei-verify-cache-v1\ncorrupted\n").unwrap();
                corrupted += 1;
            }
        }
    }
    assert!(corrupted > 0, "expected verification cache entries in {}", vdir.display());
    let (c3, o3, e3) = kei_in(root(), &["verify", "examples/verified.kei", "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(c3, 0, "{e3}");
    assert_eq!(o1, o3, "output after cache corruption differs");

    // 3. Failing functions are never cached and keep exact diagnostics/counterexamples.
    let (bc1, bo1, _) = kei_in(root(), &["verify", "examples/bugs.kei", "--json"], &[("KEI_HOME", &home_s)]);
    let (bc2, bo2, _) = kei_in(root(), &["verify", "examples/bugs.kei", "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(bc1, 1);
    assert_eq!(bc2, 1);
    assert_eq!(bo1, bo2);

    // 4. Editing a proved function to introduce a bug immediately invalidates the cache.
    let src = tmp.join("mod.kei");
    std::fs::write(&src, "fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result > x\n{\n    return x + 1\n}\n").unwrap();
    let (mc1, _, me1) = kei_in(root(), &["verify", src.to_str().unwrap(), "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(mc1, 0, "{me1}");
    std::fs::write(&src, "fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result > x\n{\n    return x\n}\n").unwrap();
    let (mc2, mo2, _) = kei_in(root(), &["verify", src.to_str().unwrap(), "--json"], &[("KEI_HOME", &home_s)]);
    assert_eq!(mc2, 1, "broken function must fail verification: {mo2}");
    assert!(mo2.contains("K0301"), "{mo2}");

    let _ = std::fs::remove_dir_all(&tmp);
}
