//! `kei doc`: API documentation pages. The pages themselves are made by
//! compiler/doc (run through `keifront --doc`); this module finds the
//! packages, names their pages and checks generated files.

use crate::{front, modsys};
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kei doc [PATH...] [--html] [--private] [-o DIR [--check]]
  PATH: a file, a package directory, DIR/... for every package below DIR,
        std for the whole standard library, or std/NAME (default .)";

/// One package to document: its name and source files.
struct Pkg {
    name: String,
    files: Vec<PathBuf>,
}

pub fn cmd(args: &[String]) -> i32 {
    let mut html = false;
    let mut private = false;
    let mut check = false;
    let mut out: Option<String> = None;
    let mut paths = vec![];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--html" => html = true,
            "--private" => private = true,
            "--check" => check = true,
            "-o" | "--out" => {
                i += 1;
                match args.get(i) {
                    Some(d) => out = Some(d.clone()),
                    None => {
                        eprintln!("{USAGE}");
                        return 2;
                    }
                }
            }
            s if s.starts_with('-') => {
                eprintln!("unknown flag `{s}`\n{USAGE}");
                return 2;
            }
            s => paths.push(s.to_string()),
        }
        i += 1;
    }
    if check && out.is_none() {
        eprintln!("--check needs -o DIR\n{USAGE}");
        return 2;
    }
    if paths.is_empty() {
        paths.push(".".into());
    }
    let scratch = crate::work_dir().join(format!("doc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let mut pkgs = vec![];
    for p in &paths {
        if let Err(e) = packages(p, &scratch, &mut pkgs) {
            eprintln!("{e}");
            return 2;
        }
    }
    pkgs.sort_by(|a, b| a.name.cmp(&b.name));
    pkgs.dedup_by(|a, b| a.name == b.name);
    if pkgs.is_empty() {
        eprintln!("kei doc: no Kei packages in {}", paths.join(" "));
        return 2;
    }
    let ext = if html { "html" } else { "md" };
    let target = match &out {
        None => None,
        Some(d) if check => Some((scratch.join("out"), PathBuf::from(d))),
        Some(d) => Some((PathBuf::from(d), PathBuf::from(d))),
    };
    if let Some((dir, _)) = &target {
        for p in &pkgs {
            let page = dir.join(page_path(&p.name, ext));
            if let Err(e) = std::fs::create_dir_all(page.parent().unwrap()) {
                eprintln!("cannot create {}: {e}", page.parent().unwrap().display());
                return 2;
            }
        }
    }
    let bin = match front::keifront() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let mut c = Command::new(&bin);
    c.args(["--doc", if html { "html" } else { "md" }]);
    if private {
        c.arg("--private");
    }
    c.arg(target.as_ref().map(|(d, _)| d.display().to_string()).unwrap_or_else(|| "-".into()));
    for p in &pkgs {
        c.arg("--page").arg(page_path(&p.name, ext)).arg(&p.name).args(&p.files);
    }
    let res = match c.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("cannot run the Kei front end {}: {e}", bin.display());
            return 2;
        }
    };
    let text = String::from_utf8_lossy(&res.stdout).to_string();
    if !res.status.success() {
        // diagnostics: (diag CODE LINE COL "file" "message" "")
        match crate::astparse::fmt_report(&text) {
            Ok((_, diags)) if !diags.is_empty() => {
                for d in &diags {
                    eprintln!("{}:{}:{}: error[{}]: {}", show_file(&d.file, &scratch), d.line, d.col, d.code, d.msg);
                }
            }
            _ => eprintln!("kei doc: the Kei front end failed: {}{}", text.trim(), String::from_utf8_lossy(&res.stderr).trim()),
        }
        let _ = std::fs::remove_dir_all(&scratch);
        return 1;
    }
    let code = match &target {
        None => {
            print!("{text}");
            0
        }
        Some((made, dest)) if check => compare(made, dest, ext),
        Some((dir, _)) => {
            eprintln!("kei doc: wrote {} page(s) and the index to {}", pkgs.len(), dir.display());
            0
        }
    };
    let _ = std::fs::remove_dir_all(&scratch);
    code
}

/// A file name in a diagnostic: the standard library's own name instead of
/// the scratch copy.
fn show_file(f: &str, scratch: &Path) -> String {
    let s = scratch.join("std").display().to_string();
    match f.strip_prefix(&s) {
        Some(rest) => format!("<std{}>", rest.rsplit_once('/').map(|(d, _)| d).unwrap_or(rest)),
        None => f.to_string(),
    }
}

/// The page of a package, relative to the output directory: its name as a
/// path (`std/strings.md`).
fn page_path(name: &str, ext: &str) -> String {
    let clean: String = name.trim_start_matches("./").trim_start_matches('/').replace("..", "_");
    format!("{clean}.{ext}")
}

fn packages(arg: &str, scratch: &Path, out: &mut Vec<Pkg>) -> Result<(), String> {
    if arg == "std" || arg.starts_with("std/") {
        let mut found = false;
        for (pkg, file, src) in modsys::STD {
            if arg == "std" || *pkg == arg {
                let dir = scratch.join(pkg);
                std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
                let f = dir.join(file);
                std::fs::write(&f, src).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
                match out.iter_mut().find(|p| p.name == *pkg) {
                    Some(p) => p.files.push(f),
                    None => out.push(Pkg { name: pkg.to_string(), files: vec![f] }),
                }
                found = true;
            }
        }
        return if found { Ok(()) } else { Err(format!("kei doc: no standard library package `{arg}`")) };
    }
    if let Some(root) = arg.strip_suffix("/...") {
        let mut dirs = vec![];
        walk(Path::new(if root.is_empty() { "." } else { root }), &mut dirs)?;
        for d in dirs {
            out.push(Pkg { name: package_name(&d), files: modsys::package_files(&d) });
        }
        return Ok(());
    }
    let p = Path::new(arg);
    if p.is_file() {
        out.push(Pkg { name: arg.trim_start_matches("./").to_string(), files: vec![p.to_path_buf()] });
        return Ok(());
    }
    if !p.is_dir() {
        return Err(format!("kei doc: no such file or directory: {arg}"));
    }
    let files = modsys::package_files(p);
    if files.is_empty() {
        return Err(format!("kei doc: no .kei files in {arg}"));
    }
    out.push(Pkg { name: package_name(p), files });
    Ok(())
}

/// Directories below `p` that hold .kei files, skipping hidden directories
/// and `target`.
fn walk(p: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !modsys::package_files(p).is_empty() {
        out.push(p.to_path_buf());
    }
    let rd = std::fs::read_dir(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let mut es: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|e| e.is_dir()).collect();
    es.sort();
    for e in es {
        let name = e.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.starts_with('.') && name != "target" {
            walk(&e, out)?;
        }
    }
    Ok(())
}

/// A package's import path when it is inside a module, otherwise its
/// directory as given.
fn package_name(dir: &Path) -> String {
    if let Ok(Some((root, m))) = modsys::find_module(dir) {
        if let (Ok(d), Ok(r)) = (dir.canonicalize(), root.canonicalize()) {
            if let Ok(rest) = d.strip_prefix(&r) {
                let rest = rest.display().to_string();
                return if rest.is_empty() { m.module } else { format!("{}/{rest}", m.module) };
            }
        }
    }
    let s = dir.display().to_string();
    let s = s.trim_start_matches("./").trim_end_matches('/');
    if s.is_empty() || s == "." {
        std::env::current_dir().ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| ".".into())
    } else {
        s.to_string()
    }
}

/// `--check`: the pages made now against those in `dest`. Pages that
/// differ, are missing, or no longer belong to a package are reported.
fn compare(made: &Path, dest: &Path, ext: &str) -> i32 {
    let mut new = vec![];
    let mut old = vec![];
    files_with(made, made, ext, &mut new);
    files_with(dest, dest, ext, &mut old);
    let mut bad = vec![];
    for f in &new {
        let a = std::fs::read(made.join(f)).unwrap_or_default();
        match std::fs::read(dest.join(f)) {
            Ok(b) if a == b => {}
            Ok(_) => bad.push(format!("{} is out of date", dest.join(f).display())),
            Err(_) => bad.push(format!("{} is missing", dest.join(f).display())),
        }
    }
    for f in &old {
        if !new.contains(f) {
            bad.push(format!("{} documents no package", dest.join(f).display()));
        }
    }
    for b in &bad {
        eprintln!("kei doc: {b}");
    }
    if bad.is_empty() {
        0
    } else {
        eprintln!("kei doc: run `kei doc` with the same arguments without --check to update");
        1
    }
}

fn files_with(root: &Path, dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut es: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    es.sort();
    for e in es {
        if e.is_dir() {
            files_with(root, &e, ext, out);
        } else if e.extension().map(|x| x == ext).unwrap_or(false) {
            out.push(e.strip_prefix(root).unwrap().to_path_buf());
        }
    }
}
