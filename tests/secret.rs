//! Roadmap S6: `Secret<T>` (ADR 0063). A secret value cannot decide a
//! branch, an index, a comparison or a division, nor go where a public value
//! is expected; `declassify` makes one public on purpose, and the
//! certificate lists where.

use std::path::{Path, PathBuf};
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn secrets_cannot_decide_what_the_program_does() {
    let cases = [
        ("err1.kei", "branch", "a secret value decides a branch"),
        ("err2.kei", "compare", "`==` on a secret value"),
        ("err3.kei", "index", "a secret value is used as an index"),
        ("err4.kei", "public_place", "a secret value (Secret<Str>) cannot go where a public Str is expected"),
        ("err5.kei", "public_place", "argument `s` of `show` is public (Str), but a secret value (Secret<Str>) was passed"),
        ("err6.kei", "public_place", "cannot print a secret value"),
        ("err7.kei", "divide", "`/` on a secret value"),
        ("err8.kei", "not_secret", "`declassify` of a value that is not secret (Str)"),
        ("err9.kei", "secret_type", "a Secret holds an Int, a Bool or a Str (or a refinement of one), not `Pair`"),
        ("err10.kei", "shift", "a secret value is used as a shift amount"),
        ("err11.kei", "branch", "`&&` on a secret value"),
        ("err12.kei", "branch", "a secret value decides a branch of a `match`"),
    ];
    for (file, reason, msg) in cases {
        let path = format!("tests/secret/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains("error[K0241]") && err.contains(msg), "{file}: {err}");
        // exactly one diagnostic: the type of the refused expression is
        // unknown afterwards, so nothing is reported twice
        assert_eq!(err.matches("error[").count(), 1, "{file}: {err}");
        let (_, out, _) = kei(&["check", &path, "--json"]);
        assert!(out.contains(&format!("\"reason\":\"{reason}\"")) || out.contains(&format!("\"reason\": \"{reason}\"")), "{file}: {out}");
    }
}

#[test]
fn what_code_may_do_with_secrets_is_proved_and_runs() {
    // `run --strict` proves every function first; contracts see the values
    let (code, out, err) = kei(&["run", "tests/secret/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "`cb \n325\n3\n0123456789abcdef\n4\n", "{err}");
}

fn declassifies(cert: &str, name: &str) -> Vec<u64> {
    let v: serde_json::Value = serde_json::from_str(cert).unwrap();
    let f = v["functions"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("{name}: {cert}"));
    f["declassifies"].as_array().unwrap().iter().map(|l| l.as_u64().unwrap()).collect()
}

#[test]
fn the_certificate_lists_each_declassify() {
    let (code, out, err) = kei(&["cert", "tests/secret/ok.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(declassifies(&out, "main"), [59, 60, 62]);
    assert!(declassifies(&out, "mask").is_empty());
    // a function that starts declassifying is a change a person reads
    let dir: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join("secret-diff");
    std::fs::create_dir_all(&dir).unwrap();
    let src = |body: &str| {
        format!("fn tag(k: Secret<Str>) -> Str {{\n    return {body}\n}}\n\nfn main(io: Io) {{\n    println(io, tag(\"k\"))\n}}\n")
    };
    // the same file before and after the change
    let prog = dir.join("tag.kei");
    std::fs::write(&prog, src("\"t\"")).unwrap();
    let (_, a, err) = kei(&["cert", prog.to_str().unwrap()]);
    assert!(declassifies(&a, "tag").is_empty(), "{err}");
    std::fs::write(&prog, src("declassify(k)")).unwrap();
    let (_, b, err) = kei(&["cert", prog.to_str().unwrap()]);
    assert_eq!(declassifies(&b, "tag"), [2], "{err}");
    let (ca, cb) = (dir.join("a.json"), dir.join("b.json"));
    std::fs::write(&ca, &a).unwrap();
    std::fs::write(&cb, &b).unwrap();
    let (_, out, err) = kei(&["cert", "--diff", ca.to_str().unwrap(), cb.to_str().unwrap()]);
    assert!(out.contains("declassify_added") || err.contains("declassify_added"), "{out}{err}");
}
