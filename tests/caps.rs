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
