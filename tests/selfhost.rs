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
