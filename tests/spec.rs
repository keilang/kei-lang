//! Roadmap X3: `kei spec` prints the language reference for models and the
//! proof patterns. Its examples must stay true: every `kei` code block is a
//! complete file that `kei verify --strict` proves, and the text must keep
//! up with the language (every keyword, diagnostic code and std package is
//! mentioned) and fit a model's context (ADR 0037).

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn kei(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(root()).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn spec() -> String {
    let (code, out, err) = kei(&["spec"]);
    assert_eq!(code, 0, "{err}");
    out
}

fn kei_blocks(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("```kei\n") {
        let body = &rest[i + 7..];
        let end = body.find("```").expect("closed block");
        out.push(body[..end].to_string());
        rest = &body[end + 3..];
    }
    out
}

/// A deliberately high estimate of the token count: every run of letters
/// costs one token per 4 letters (at least one), every run of digits one per
/// 2 digits, and every other non-blank character one token. Real
/// tokenizers merge more than this.
fn token_estimate(text: &str) -> usize {
    let cs: Vec<char> = text.chars().collect();
    let (mut n, mut i) = (0, 0);
    while i < cs.len() {
        let c = cs[i];
        let mut j = i + 1;
        if c.is_ascii_alphabetic() {
            while j < cs.len() && cs[j].is_ascii_alphabetic() {
                j += 1;
            }
            n += (j - i).div_ceil(4);
        } else if c.is_ascii_digit() {
            while j < cs.len() && cs[j].is_ascii_digit() {
                j += 1;
            }
            n += (j - i).div_ceil(2);
        } else if !c.is_whitespace() {
            n += 1;
        }
        i = j;
    }
    n
}

#[test]
fn the_spec_fits_in_30k_tokens() {
    let s = spec();
    let t = token_estimate(&s);
    eprintln!("kei spec: {} bytes, at most about {t} tokens", s.len());
    assert!(t <= 30_000, "kei spec is about {t} tokens; the roadmap allows 30k");
}

#[test]
fn every_code_block_is_proved() {
    let s = spec();
    let blocks = kei_blocks(&s);
    assert!(blocks.len() >= 25, "{} blocks", blocks.len());
    let dir = std::env::temp_dir().join(format!("kei-spec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = vec![];
    for (i, b) in blocks.iter().enumerate() {
        let f = dir.join(format!("block{i:02}.kei"));
        std::fs::write(&f, b).unwrap();
        let (code, out, err) = kei(&["verify", f.to_str().unwrap(), "--strict"]);
        if code != 0 {
            failures.push(format!("block {i}:\n{b}\n{out}{err}"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n----\n"));
}

#[test]
fn every_pattern_file_is_printed() {
    let mut files: Vec<String> = std::fs::read_dir(root().join("docs/spec/patterns"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".kei"))
        .collect();
    files.sort();
    let s = spec();
    for f in &files {
        let src = std::fs::read_to_string(root().join("docs/spec/patterns").join(f)).unwrap();
        assert!(s.contains(&format!("### {f}")) && s.contains(src.trim_end()), "{f} is not in `kei spec` (add it to src/spec.rs)");
    }
}

#[test]
fn the_spec_names_every_keyword_code_and_std_package() {
    let s = spec();
    let lex = std::fs::read_to_string(root().join("compiler/lex/lex.kei")).unwrap();
    let kws = &lex[lex.find("let kws = [").unwrap()..];
    let kws = &kws[..kws.find(']').unwrap()];
    let mut missing = vec![];
    for kw in kws.split('"').skip(1).step_by(2) {
        if !s.contains(&format!(" {kw} ")) && !s.contains(&format!(" {kw}`")) && !s.contains(&format!("`{kw} ")) {
            missing.push(format!("keyword {kw}"));
        }
    }
    let diag = std::fs::read_to_string(root().join("src/diag.rs")).unwrap();
    for part in diag.split("\"K").skip(1) {
        let code = &part[..4];
        if code.chars().all(|c| c.is_ascii_digit()) && part[4..].starts_with("\" =>") && !s.contains(&format!("`K{code}`")) {
            missing.push(format!("code K{code}"));
        }
    }
    let modsys = std::fs::read_to_string(root().join("src/modsys.rs")).unwrap();
    for part in modsys.split("(\"std/").skip(1) {
        let pkg = &part[..part.find('"').unwrap()];
        if !pkg.is_empty() && pkg.chars().all(|c| c.is_ascii_alphanumeric()) && !s.contains(&format!("`std/{pkg}`")) {
            missing.push(format!("package std/{pkg}"));
        }
    }
    assert!(missing.is_empty(), "kei spec does not mention: {missing:?}");
}

#[test]
fn the_skill_and_the_mcp_resource_point_to_the_spec() {
    let (code, skill, _) = kei(&["spec", "--skill"]);
    assert_eq!(code, 0);
    assert!(skill.starts_with("---\nname: kei\ndescription: "), "{skill}");
    assert!(skill.contains("`kei spec`"));

    let mut child = Command::new(env!("CARGO_BIN_EXE_kei"))
        .arg("mcp")
        .current_dir(root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run kei mcp");
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {"uri": "kei://spec"}})).unwrap();
    drop(stdin);
    let line = BufReader::new(child.stdout.take().unwrap()).lines().next().unwrap().unwrap();
    child.wait().unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["result"]["contents"][0]["text"].as_str().unwrap().trim_end(), spec().trim_end());
}
