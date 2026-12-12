//! The self-hosted compiler pieces in compiler/ must agree with the Rust
//! implementation. Requires z3 and a C compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

fn kei(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run kei")
}

fn kei_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() && name != "target" && !name.starts_with('.') {
            kei_files(&p, out);
        } else if name.ends_with(".kei") {
            out.push(p);
        }
    }
}

#[test]
fn kei_lexer_is_verified_and_matches_the_rust_lexer() {
    let o = kei(&["verify", "compiler/lex"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let bin = std::env::temp_dir().join(format!("keilex-{}", std::process::id()));
    let o = kei(&["build", "compiler/keilex", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    assert!(files.len() > 20);
    for f in &files {
        let want = kei(&["tokens", f.to_str().unwrap()]);
        let got = Command::new(&bin).arg(f).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&want.stdout), String::from_utf8_lossy(&got.stdout), "token streams differ for {}", f.display());
        assert_eq!(want.status.code(), got.status.code(), "{}", f.display());
    }
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn kei_parser_is_verified_and_matches_the_rust_parser() {
    let o = kei(&["verify", "compiler/parse"]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let bin = std::env::temp_dir().join(format!("keiparse-{}", std::process::id()));
    let o = kei(&["build", "compiler/keiparse", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    // syntax errors and desugaring corner cases
    let dir = std::env::temp_dir().join(format!("keiparse-cases-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        "fn f() { a.b[g(1)].c[2] = 3 }",
        "fn f() { xs[i + 1] = 2\n p.q.r = 1 }",
        "fn f() { (x) = 1 }",
        "fn f() { f(x).a = 1 }",
        "fn f() { a < b < c }",
        "fn f() -> Int { return -9223372036854775808 }",
        "fn f() -> Int { return 9223372036854775808 }",
        "import os \"a/b-c\"\nimport \"x/y-z\"\nfn f() { os.X { a: 1 } }",
        "fn f() { g(&x, 1) }",
        "pub",
        "fn f() {} import \"a\"",
        "spec x",
        "fn f() { match x { A(a, b) => { return } _ => {} } }",
        "fn f(",
    ];
    for (i, c) in cases.iter().enumerate() {
        let f = dir.join(format!("case{i}.kei"));
        std::fs::write(&f, c).unwrap();
        files.push(f);
    }
    for f in &files {
        let want = kei(&["ast", f.to_str().unwrap()]);
        let got = Command::new(&bin).arg(f).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&want.stdout), String::from_utf8_lossy(&got.stdout), "ASTs differ for {}", f.display());
        assert_eq!(want.status.code(), got.status.code(), "{}", f.display());
    }
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir_all(&dir);
}
