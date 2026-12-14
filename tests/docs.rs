//! Roadmap D6: the Kei code in the documentation is the language as it is.
//! Every ```kei block of docs/*.md and the READMEs must pass `kei check`;
//! a block that is deliberately incomplete (it uses names from the text
//! around it, or elides parts with `...`) is fenced as ```kei fragment.
//! docs/spec (tests/spec.rs) and docs/by-example (tests/examples.rs) are
//! checked more strictly elsewhere.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The ```kei blocks of a Markdown text: (line of the fence, code).
fn kei_blocks(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let indent = lines[i].len() - lines[i].trim_start().len();
        if lines[i].trim_start() == "```kei" {
            let start = i + 1;
            let mut code = String::new();
            i += 1;
            while i < lines.len() && lines[i].trim_start() != "```" {
                code.push_str(lines[i].get(indent..).unwrap_or(lines[i].trim_start()));
                code.push('\n');
                i += 1;
            }
            out.push((start, code));
        }
        i += 1;
    }
    out
}

#[test]
fn kei_code_in_the_documentation_type_checks() {
    let mut docs: Vec<PathBuf> = std::fs::read_dir(root().join("docs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
        .collect();
    docs.push(root().join("README.md"));
    docs.push(root().join("README.en.md"));
    docs.sort();
    let dir = std::env::temp_dir().join(format!("kei-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut checked = 0;
    let mut failures = Vec::new();
    for doc in &docs {
        let text = std::fs::read_to_string(doc).unwrap();
        for (line, code) in kei_blocks(&text) {
            let f = dir.join("block.kei");
            std::fs::write(&f, &code).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(["check", f.to_str().unwrap()]).current_dir(&dir).output().unwrap();
            checked += 1;
            if !out.status.success() {
                let rel = doc.strip_prefix(root()).unwrap_or(Path::new(""));
                failures.push(format!(
                    "{}:{line}: {}{}",
                    rel.display(),
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(checked >= 20, "only {checked} blocks found");
    assert!(
        failures.is_empty(),
        "blocks that do not type-check (fence them as ```kei fragment if they are partial):\n{}",
        failures.join("\n")
    );
}
