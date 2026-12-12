//! `kei fmt`: the one layout for Kei source. The formatting itself is
//! compiler/fmt (run through keifront --fmt); this module finds the files
//! and reports.

use crate::{astparse, front};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kei fmt [--check] [--json] [PATH...]   (PATH: a file or directory, default .)\n       kei fmt --stdout FILE";

/// The .kei files under `p` (recursively), skipping hidden directories and
/// `target`.
fn collect(p: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if p.is_file() {
        out.push(p.to_path_buf());
        return Ok(());
    }
    let rd = std::fs::read_dir(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let mut es: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    es.sort();
    for e in es {
        let name = e.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if e.is_dir() {
            if !name.starts_with('.') && name != "target" {
                collect(&e, out)?;
            }
        } else if name.ends_with(".kei") {
            out.push(e);
        }
    }
    Ok(())
}

pub fn cmd(args: &[String]) -> i32 {
    let mut check = false;
    let mut json = false;
    let mut stdout = false;
    let mut paths = vec![];
    for a in args {
        match a.as_str() {
            "--check" => check = true,
            "--json" => json = true,
            "--stdout" => stdout = true,
            s if s.starts_with('-') => {
                eprintln!("unknown flag `{s}`\n{USAGE}");
                return 2;
            }
            s => paths.push(s.strip_suffix("/...").unwrap_or(s).to_string()),
        }
    }
    if stdout && (check || json || paths.len() != 1) {
        eprintln!("{USAGE}");
        return 2;
    }
    if paths.is_empty() {
        paths.push(".".into());
    }
    let mut files = vec![];
    for p in &paths {
        if let Err(e) = collect(Path::new(p), &mut files) {
            eprintln!("{e}");
            return 2;
        }
    }
    let bin = match front::keifront() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    if stdout {
        let out = match Command::new(&bin).args(["--fmt", "stdout"]).arg(&files[0]).output() {
            Ok(o) => o,
            Err(e) => {
                eprintln!("cannot run the Kei front end {}: {e}", bin.display());
                return 2;
            }
        };
        if out.status.success() {
            use std::io::Write;
            let _ = std::io::stdout().write_all(&out.stdout);
            return 0;
        }
        return report(&[], &String::from_utf8_lossy(&out.stdout), false, false);
    }
    let mode = if check { "check" } else { "write" };
    let mut text = String::new();
    // a few hundred files per run keeps the command line short
    for chunk in files.chunks(200) {
        match Command::new(&bin).args(["--fmt", mode]).args(chunk).output() {
            Ok(o) => text.push_str(&String::from_utf8_lossy(&o.stdout)),
            Err(e) => {
                eprintln!("cannot run the Kei front end {}: {e}", bin.display());
                return 2;
            }
        }
    }
    report(&files, &text, check, json)
}

fn report(files: &[PathBuf], text: &str, check: bool, json: bool) -> i32 {
    let (changed, diags) = match astparse::fmt_report(text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("bad output from the Kei front end: {e}");
            return 2;
        }
    };
    if json {
        let ds: Vec<_> =
            diags.iter().map(|d| json!({"code": d.code, "file": d.file, "line": d.line, "col": d.col, "message": d.msg})).collect();
        let key = if check { "unformatted" } else { "formatted" };
        println!("{}", json!({ key: changed, "files": files.len(), "diagnostics": ds }));
    } else {
        for c in &changed {
            println!("{c}");
        }
        for d in &diags {
            eprintln!("{}:{}:{}: error[{}]: {}", d.file, d.line, d.col, d.code, d.msg);
        }
        if check && !changed.is_empty() {
            eprintln!("{} file(s) need `kei fmt`", changed.len());
        }
    }
    if !diags.is_empty() || (check && !changed.is_empty()) {
        1
    } else {
        0
    }
}
