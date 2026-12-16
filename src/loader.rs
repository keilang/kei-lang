//! Module resolution for the `kei` command: the module containing a path
//! and its build list, which the Kei front end receives (compiler/load
//! loads, qualifies and links the packages, ADR 0001), and the imports of a
//! module for `kei mod tidy`.

use crate::diag::{Diag, Span};
use crate::modsys::{self, BuildList};
use std::path::{Path, PathBuf};

type Resolved = (Option<(std::path::PathBuf, modsys::ModFile)>, BuildList);

/// The module containing `input` and its build list (shared with the Kei
/// front end, which receives the build list from the `kei` command).
pub fn resolve(input: &Path) -> Result<Resolved, (Vec<Diag>, Vec<String>)> {
    let display = input.display().to_string();
    let module = match modsys::find_module(input) {
        Ok(m) => m,
        Err(e) => return Err((vec![Diag::error("K0224", Span::default(), e)], vec![display])),
    };
    let bl = match &module {
        Some((root, m)) => match modsys::build_list(root, m, false, false) {
            Ok(b) => b,
            Err(e) => {
                return Err((
                    vec![Diag::error("K0224", Span::default(), e.clone()).with_hint(if e.contains("checksum mismatch") {
                        "inspect the dependency; if the change is expected, delete its line from kei.sum and run `kei mod tidy`"
                    } else {
                        "run `kei mod tidy` to download and pin dependencies"
                    })],
                    vec![display],
                ))
            }
        },
        None => BuildList::default(),
    };
    Ok((module, bl))
}

/// Every import path used by the `.kei` files under a module root (all
/// packages), for `kei mod tidy`.
pub fn scan_imports(root: &Path) -> Vec<(String, String, Span)> {
    let mut out = Vec::new();
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            let mut es: Vec<_> = rd.flatten().collect();
            es.sort_by_key(|e| e.file_name());
            for e in es {
                let p = e.path();
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') || n == "target" {
                    continue;
                }
                if p.is_dir() {
                    if !p.join("kei.mod").exists() {
                        walk(&p, out);
                    }
                } else if n.ends_with(".kei") {
                    out.push(p);
                }
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            if let Some(path) = import_path(line) {
                let span = Span { line: (n + 1) as u32, col: 1, ..Span::default() };
                out.push((path, f.display().to_string(), span));
            }
        }
    }
    out
}

/// The path of an import declaration `import "p"` or `import alias "p"`,
/// which stands alone on its line (`kei fmt` keeps it so).
fn import_path(line: &str) -> Option<String> {
    let rest = line.strip_prefix("import ")?;
    let (_, after) = rest.split_once('"')?;
    let (path, _) = after.split_once('"')?;
    Some(path.to_string())
}
