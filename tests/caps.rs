//! Roadmap V4: fine-grained capabilities. `Io` can be passed for a narrower
//! capability (`Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc`, `Console`), never
//! the other way round, and `kei cert` lists what each function takes
//! (ADR 0029).

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn narrow_capabilities_are_proved_run_and_listed() {
    let (code, out, err) = kei(&["run", "tests/caps/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "hello, kei\nhello, clock\n42\n0\n");
    let (code, out, err) = kei(&["cert", "tests/caps/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let caps = |name: &str| -> Vec<String> {
        let f = v["functions"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("{name}: {out}"));
        f["capabilities"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()
    };
    assert_eq!(caps("greet"), ["Console"]);
    assert_eq!(caps("stamp"), ["Clock", "Console"]);
    assert!(caps("twice").is_empty());
    assert_eq!(caps("main"), ["Io"]);
}

#[test]
fn misused_capabilities_are_reported() {
    for (file, code, msg) in [
        ("err1", "K0209", "`std/os.write_file` needs the capability `Fs`, but `Console` was passed"),
        ("err2", "K0209", "`wide` needs the capability `Io`, but `Console` was passed"),
        ("err3", "K0201", "unknown variable `io`"),
        ("err4", "K0202", "`Net` cannot be stored in data"),
        ("err5", "K0211", "`main` must be"),
    ] {
        let (status, out, err) = kei(&["check", &format!("tests/caps/{file}.kei")]);
        assert_ne!(status, 0, "{file}");
        let all = out + &err;
        assert!(all.contains(&format!("error[{code}]")) && all.contains(msg), "{file}: {all}");
    }
}

#[test]
fn added_capabilities_are_flagged_for_review() {
    let dir = std::env::temp_dir().join(format!("kei-caps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, cap: &str| {
        let p = dir.join(name);
        std::fs::write(&p, format!("fn show(c: {cap}) {{\n    println(c, 1)\n}}\n\nfn main(io: Io) {{\n    show(io)\n}}\n")).unwrap();
        p
    };
    let old = write("old.kei", "Console");
    let new = write("new.kei", "Io");
    let cert = |p: &Path, out: &str| {
        let (code, json, err) = kei(&["cert", p.to_str().unwrap()]);
        assert_eq!(code, 0, "{err}");
        let f = dir.join(out);
        std::fs::write(&f, json.replace(p.to_str().unwrap(), "prog.kei")).unwrap();
        f
    };
    let (a, b) = (cert(&old, "old.json"), cert(&new, "new.json"));
    let (_, out, _) = kei(&["cert", "--diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let added = v["changes"].as_array().unwrap().iter().find(|c| c["kind"] == "capabilities_added").unwrap_or_else(|| panic!("{out}"));
    assert_eq!(added["to"], "Io");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR 0057: `capability Server = Net + Clock` names a set. A set can be
/// passed for any capability it holds or a smaller set; cert lists its members.
#[test]
fn named_capability_sets_narrow_what_a_function_can_do() {
    let (code, out, err) = kei(&["run", "tests/caps/sets/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "0 serving\ndone\n");
    let (code, out, err) = kei(&["cert", "tests/caps/sets/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let caps = |name: &str| -> Vec<String> {
        let f = v["functions"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("{name}: {out}"));
        f["capabilities"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()
    };
    assert_eq!(caps("log"), ["Clock", "Console"]);
    assert_eq!(caps("serve"), ["Clock", "Console", "Net"]);
    for (file, code, msg) in [
        ("wider", "K0209", "`write_note` needs the capability `Fs`, but `Console` was passed"),
        ("io_member", "K0209", "`Io` cannot be a member of a capability set"),
        ("unknown", "K0209", "unknown capability `Http`"),
        ("cycle", "K0209", "capability `A` is defined in terms of itself"),
        ("dup", "K0205", "duplicate name `Server`"),
    ] {
        let (status, out, err) = kei(&["check", &format!("tests/caps/sets/{file}.kei")]);
        assert_ne!(status, 0, "{file}");
        let all = out + &err;
        assert!(all.contains(&format!("error[{code}]")) && all.contains(msg), "{file}: {all}");
    }
}

/// Review findings on ADR 0057: names stay in their package, cannot reuse
/// another declaration's name or a built-in one, and deep or cyclic sets are
/// checked in polynomial time.
#[test]
fn capability_set_names_are_scoped_and_checked_quickly() {
    for (dir, code, msg) in [
        ("leak", "K0201", "unknown type `Ghost`"),
        ("clash", "K0205", "duplicate name `secret`"),
        ("builtin", "K0205", "duplicate name `Net`"),
    ] {
        let (status, out, err) = kei(&["check", &format!("tests/caps/sets/{dir}")]);
        assert_ne!(status, 0, "{dir}");
        let all = out + &err;
        assert!(all.contains(&format!("error[{code}]")) && all.contains(msg), "{dir}: {all}");
    }
    let dir = std::env::temp_dir().join(format!("kei-capsets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 2^40 paths through 41 declarations, and a cycle reached from 40 more
    let mut deep = String::new();
    for i in 0..40 {
        deep.push_str(&format!("capability A{i} = A{} + A{}\n", i + 1, i + 1));
    }
    deep.push_str("capability A40 = Net\n\nfn f(a: A0) {\n}\n\nfn main(io: Io) {\n    f(io)\n}\n");
    let mut cyc = String::from("capability X = A\ncapability A = B + C\ncapability B = A\ncapability C = A\n");
    for i in 0..40 {
        cyc.push_str(&format!("capability P{i} = X + Net\n"));
    }
    cyc.push_str("\nfn main(io: Io) {\n}\n");
    for (name, src, ok) in [("deep.kei", deep, true), ("cyc.kei", cyc, false)] {
        let p = dir.join(name);
        std::fs::write(&p, src).unwrap();
        let t = std::time::Instant::now();
        let (status, out, err) = kei(&["check", p.to_str().unwrap()]);
        assert_eq!(status == 0, ok, "{name}: {out}{err}");
        assert!(t.elapsed().as_secs() < 20, "{name} took {:?}", t.elapsed());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
