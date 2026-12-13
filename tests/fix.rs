//! Roadmap D2: diagnostics show the source line with a caret, and carry a
//! machine-applicable `fix` that `kei fix` applies. Each `tests/fix/NAME.broken`
//! (a mistake an AI or a person brings from another language, or a missing
//! clause) becomes exactly `NAME.fixed`, which checks without errors. The
//! fixtures are not `.kei` files so that `kei fmt --check .` skips them.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn every_fixture_is_repaired_exactly() {
    let dir = std::env::temp_dir().join(format!("kei-fix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/fix"))
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".broken").map(str::to_string))
        .collect();
    names.sort();
    assert!(names.len() >= 20, "{names:?}");
    let mut codes = std::collections::BTreeSet::new();
    for n in &names {
        let src = root().join(format!("tests/fix/{n}.broken"));
        let want = std::fs::read_to_string(root().join(format!("tests/fix/{n}.fixed"))).unwrap();
        let file = dir.join(format!("{n}.kei"));
        std::fs::copy(&src, &file).unwrap();
        let f = file.to_str().unwrap();
        // the error carries a fix in JSON
        let (code, out, _) = kei(&["check", f, "--json"]);
        assert_eq!(code, 1, "{n} should fail to check");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let d = v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["fix"]["edits"].as_array().is_some_and(|e| !e.is_empty()))
            .unwrap_or_else(|| panic!("{n}: no fix in {v}"));
        codes.insert(d["code"].as_str().unwrap().to_string());
        // `--dry-run` writes nothing
        kei(&["fix", f, "--dry-run"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), std::fs::read_to_string(&src).unwrap(), "{n}: --dry-run changed the file");
        let (code, _, err) = kei(&["fix", f]);
        assert_eq!(code, 0, "{n}: {err}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), want, "{n}");
        let (code, _, err) = kei(&["check", f]);
        assert_eq!(code, 0, "{n}: {err}");
    }
    // the fixtures cover many kinds of error, not one
    assert!(codes.len() >= 8, "{codes:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn fixed_fixtures_are_formatted() {
    for e in std::fs::read_dir(root().join("tests/fix")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "fixed") {
            let (code, out, err) = kei(&["fmt", "--stdout", p.to_str().unwrap()]);
            assert_eq!(code, 0, "{err}");
            assert_eq!(out, std::fs::read_to_string(&p).unwrap(), "{} is not in kei fmt layout", p.display());
        }
    }
}

#[test]
fn diagnostics_show_the_source_line() {
    for e in std::fs::read_dir(root().join("tests/ui")).unwrap() {
        let p = e.unwrap().path();
        let (code, _, err) = kei(&["check", p.to_str().unwrap()]);
        assert_eq!(code, 1, "{}", p.display());
        // `  N | source` followed by a caret line
        let lines: Vec<&str> = err.lines().collect();
        let at = lines.iter().position(|l| l.trim_start().split_once(" | ").is_some_and(|(n, _)| n.trim().parse::<u32>().is_ok()));
        let at = at.unwrap_or_else(|| panic!("no source excerpt for {}:\n{err}", p.display()));
        assert!(lines[at + 1].contains('^'), "no caret under the source for {}:\n{err}", p.display());
    }
}

#[test]
fn an_ambiguous_misspelling_gets_no_fix() {
    // a misspelling with two equally close names gets no fix at all
    let dir = std::env::temp_dir().join(format!("kei-fix-tie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("tie.kei");
    let src = "fn f(ab: Int, ac: Int) -> Int {\n    return ad\n}\n\nfn main() {\n}\n";
    std::fs::write(&file, src).unwrap();
    let (code, _, err) = kei(&["fix", file.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("0 fix(es) applied"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), src);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn unknown_string_escapes_are_errors_without_a_guess() {
    let dir = std::env::temp_dir().join(format!("kei-esc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("esc.kei");
    std::fs::write(&f, "fn main(io: Io) {\n    println(io, \"ok \\\" \\\\ \\' then \\e[0m\")\n}\n").unwrap();
    let (code, out, _) = kei(&["check", f.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let d = &v["diagnostics"][0];
    assert_eq!(d["code"], "K0101", "{v}");
    assert_eq!((d["line"].as_i64(), d["col"].as_i64()), (Some(2), Some(35)), "{v}");
    assert!(d["message"].as_str().unwrap().starts_with("unknown escape `\\e` in string literal"), "{v}");
    // only the NUL byte has an obvious repair
    assert!(d["fix"].is_null(), "{v}");
    std::fs::remove_dir_all(&dir).ok();
}
