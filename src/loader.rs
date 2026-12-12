//! Loads the main package and everything it imports, qualifies names, and
//! links all packages into a single `Program`.
//!
//! Names declared in the main package keep their plain names. Names declared
//! in an imported package `P` become `P.name` (e.g. `std/math.abs`), and a
//! reference `alias.name` in an importer resolves to that qualified name if
//! `name` is declared `pub` in `P`.

use crate::ast::*;
use crate::diag::{Diag, Span};
use crate::modsys::{self, BuildList, ModFile, PkgSource};
use crate::names::{self, Kind};
use crate::{lexer, parser};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct Loaded {
    pub prog: Program,
    pub files: Vec<String>,
    #[allow(dead_code)]
    pub module: Option<(PathBuf, ModFile)>,
}

#[derive(Default)]
struct PkgInfo {
    /// top-level names (fns, types) -> public
    decls: HashMap<String, bool>,
    /// variant names -> public (enum is public)
    variants: HashMap<String, bool>,
}

struct Loader {
    files: Vec<String>,
    module: Option<(PathBuf, ModFile)>,
    bl: BuildList,
    pkgs: HashMap<String, PkgInfo>,
    stack: Vec<String>,
    out: Program,
    diags: Vec<Diag>,
}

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

pub fn load(input: &Path) -> Result<Loaded, (Vec<Diag>, Vec<String>)> {
    let display = input.display().to_string();
    let (module, bl) = resolve(input)?;
    let mut l = Loader {
        files: vec![display.clone()],
        module,
        bl,
        pkgs: HashMap::new(),
        stack: Vec::new(),
        out: Program::default(),
        diags: Vec::new(),
    };
    let sources: Vec<(String, String)> = if input.is_dir() {
        let fs = modsys::package_files(input);
        if fs.is_empty() {
            return Err((vec![Diag::error("K0222", Span::default(), format!("no .kei files in {display}"))], l.files));
        }
        fs.iter().map(|p| (p.display().to_string(), std::fs::read_to_string(p).unwrap_or_default())).collect()
    } else {
        match std::fs::read_to_string(input) {
            Ok(s) => vec![(display.clone(), s)],
            Err(e) => return Err((vec![Diag::error("K0222", Span::default(), format!("cannot read {display}: {e}"))], l.files)),
        }
    };
    l.load_pkg("", sources, true);
    if !l.diags.is_empty() {
        return Err((l.diags, l.files));
    }
    Ok(Loaded { prog: l.out, files: l.files, module: l.module })
}

impl Loader {
    fn load_pkg(&mut self, key: &str, sources: Vec<(String, String)>, is_main: bool) {
        // parse every file of the package
        let mut parsed: Vec<Program> = Vec::new();
        for (path, text) in sources {
            let id = self.files.len() as u16;
            self.files.push(path);
            let toks = match lexer::lex(&text, id) {
                Ok(t) => t,
                Err(d) => {
                    self.diags.push(d);
                    continue;
                }
            };
            match parser::Parser::new(toks).program() {
                Ok(p) => parsed.push(p),
                Err(d) => self.diags.push(d),
            }
        }
        if !self.diags.is_empty() {
            return;
        }
        let mut info = PkgInfo::default();
        for p in &parsed {
            for f in &p.fns {
                info.decls.insert(f.name.clone(), f.public);
            }
            for t in &p.types {
                info.decls.insert(t.name.clone(), t.public);
            }
            for s in &p.structs {
                info.decls.insert(s.name.clone(), s.public);
            }
            for e in &p.enums {
                info.decls.insert(e.name.clone(), e.public);
                for v in &e.variants {
                    info.variants.insert(v.name.clone(), e.public);
                }
            }
        }
        // load imports first
        self.stack.push(key.to_string());
        for p in &parsed {
            let mut seen_alias = HashSet::new();
            for imp in &p.imports {
                if !seen_alias.insert(imp.alias.clone()) {
                    self.diags.push(Diag::error("K0205", imp.span, format!("import alias `{}` is used twice", imp.alias)));
                    continue;
                }
                if self.stack.contains(&imp.path) {
                    self.diags.push(Diag::error("K0221", imp.span, format!("import cycle: {} -> {}", self.stack.join(" -> "), imp.path)));
                    continue;
                }
                if self.pkgs.contains_key(&imp.path) {
                    continue;
                }
                match modsys::locate(&imp.path, self.module.as_ref(), &self.bl) {
                    None => {
                        let hint = if imp.path.starts_with("std") {
                            format!("available std packages: {}", modsys::STD.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))
                        } else if self.module.is_none() {
                            "create a module with `kei mod init <path>` to use non-std packages".into()
                        } else {
                            format!("run `kei get {}` (or `kei mod tidy`)", imp.path)
                        };
                        self.diags.push(Diag::error("K0222", imp.span, format!("cannot find package \"{}\"", imp.path)).with_hint(hint));
                    }
                    Some(PkgSource::Std(files)) => self.load_pkg(&imp.path, files, false),
                    Some(PkgSource::Dir(d)) => {
                        let fs = modsys::package_files(&d);
                        if fs.is_empty() {
                            self.diags.push(Diag::error(
                                "K0222",
                                imp.span,
                                format!("package \"{}\" has no .kei files ({})", imp.path, d.display()),
                            ));
                            continue;
                        }
                        let srcs = fs.iter().map(|p| (p.display().to_string(), std::fs::read_to_string(p).unwrap_or_default())).collect();
                        self.load_pkg(&imp.path, srcs, false);
                    }
                }
            }
        }
        self.stack.pop();
        if !self.diags.is_empty() {
            return;
        }
        // qualify names and link (in place to avoid cloning every AST)
        for mut p in parsed {
            let aliases: HashMap<String, String> = p.imports.iter().map(|i| (i.alias.clone(), i.path.clone())).collect();
            let pkgs = &self.pkgs;
            let mut used: HashSet<String> = HashSet::new();
            let mut resolve = |kind: Kind, n: &mut String| {
                if let Some((alias, member)) = n.split_once('.') {
                    if let Some(path) = aliases.get(alias) {
                        used.insert(alias.to_string());
                        if let Some(pi) = pkgs.get(path) {
                            let public = match kind {
                                Kind::Variant => pi.variants.get(member).copied(),
                                Kind::Var | Kind::Callee => pi.decls.get(member).copied().or_else(|| pi.variants.get(member).copied()),
                                _ => pi.decls.get(member).copied(),
                            };
                            if public == Some(true) {
                                *n = format!("{path}.{member}");
                            }
                        }
                    }
                    return; // unresolved: reported by the type checker
                }
                if !is_main {
                    let local = match kind {
                        Kind::Var | Kind::Variant => info.variants.contains_key(n.as_str()),
                        Kind::Callee => info.decls.contains_key(n.as_str()) || info.variants.contains_key(n.as_str()),
                        Kind::Fn | Kind::Type => info.decls.contains_key(n.as_str()),
                    };
                    if local {
                        *n = format!("{key}.{n}");
                    }
                }
            };
            names::rename_program(&mut p, &mut resolve);
            for imp in &p.imports {
                if !used.contains(&imp.alias) {
                    self.diags.push(
                        Diag::error("K0223", imp.span, format!("package \"{}\" is imported but not used", imp.path))
                            .with_hint("remove the import; unused imports are errors so every dependency is intentional"),
                    );
                }
            }
            self.out.types.extend(p.types);
            self.out.structs.extend(p.structs);
            self.out.enums.extend(p.enums);
            self.out.fns.extend(p.fns);
        }
        self.pkgs.insert(key.to_string(), info);
    }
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
        if let Ok(toks) = lexer::lex(&text, 0) {
            if let Ok(p) = parser::Parser::new(toks).program() {
                for i in p.imports {
                    out.push((i.path, f.display().to_string(), i.span));
                }
            }
        }
    }
    out
}
