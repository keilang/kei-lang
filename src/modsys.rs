//! Modules and packages, in the spirit of Go modules.
//!
//! - A *module* is a directory tree with a `kei.mod` file at its root. Its path
//!   (e.g. `github.com/alice/geom`) is also where it can be fetched with git.
//! - A *package* is one directory of `.kei` files inside a module. It is
//!   imported by module path + subdirectory: `import "github.com/alice/geom/vec"`.
//! - `kei.mod` lists required modules with exact versions (git tags, or
//!   `v0.0.0-<commit>` pseudo-versions). The build uses Minimal Version
//!   Selection over the requirement graph.
//! - `kei.sum` pins a SHA-256 of each downloaded module's sources.
//! - Downloaded modules live in `$KEI_HOME/pkg/mod/<module>@<version>`
//!   (default `~/.kei`). `replace <module> => <dir>` uses a local directory.
//! - `std/...` packages are embedded in the compiler.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const STD: &[(&str, &str, &str)] = &[
    ("std/core", "core.kei", include_str!("../std/core/core.kei")),
    ("std/math", "math.kei", include_str!("../std/math/math.kei")),
    ("std/arrays", "arrays.kei", include_str!("../std/arrays/arrays.kei")),
    ("std/os", "os.kei", include_str!("../std/os/os.kei")),
    ("std/net", "net.kei", include_str!("../std/net/net.kei")),
    ("std/http", "http.kei", include_str!("../std/http/http.kei")),
    ("std/encoding", "encoding.kei", include_str!("../std/encoding/encoding.kei")),
    ("std/strings", "strings.kei", include_str!("../std/strings/strings.kei")),
    ("std/strmap", "strmap.kei", include_str!("../std/strmap/strmap.kei")),
    ("std/intmap", "intmap.kei", include_str!("../std/intmap/intmap.kei")),
    ("std/hashmap", "hashmap.kei", include_str!("../std/hashmap/hashmap.kei")),
    ("std/strconv", "strconv.kei", include_str!("../std/strconv/strconv.kei")),
    ("std/fmt", "fmt.kei", include_str!("../std/fmt/fmt.kei")),
    ("std/json", "json.kei", include_str!("../std/json/json.kei")),
    ("std/crypto", "crypto.kei", include_str!("../std/crypto/crypto.kei")),
    ("std/tls", "tls.kei", include_str!("../std/tls/tls.kei")),
    ("std/x509", "x509.kei", include_str!("../std/x509/x509.kei")),
    ("std/path", "path.kei", include_str!("../std/path/path.kei")),
    ("std/fs", "fs.kei", include_str!("../std/fs/fs.kei")),
    ("std/time", "time.kei", include_str!("../std/time/time.kei")),
    ("std/rand", "rand.kei", include_str!("../std/rand/rand.kei")),
];

#[derive(Debug, Clone, Default)]
pub struct ModFile {
    pub module: String,
    pub kei: String,
    pub require: BTreeMap<String, String>,
    pub replace: BTreeMap<String, String>,
}

impl ModFile {
    pub fn parse(text: &str) -> Result<ModFile, String> {
        let mut m = ModFile::default();
        let mut block: Option<&str> = None;
        for (ln, raw) in text.lines().enumerate() {
            let line = raw.split("//").next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            if line == ")" {
                block = None;
                continue;
            }
            let (kw, rest) = match block {
                Some(b) => (b, line),
                None => {
                    let mut it = line.splitn(2, char::is_whitespace);
                    let kw = it.next().unwrap();
                    let rest = it.next().unwrap_or("").trim();
                    if rest == "(" {
                        block = Some(match kw {
                            "require" => "require",
                            "replace" => "replace",
                            _ => return Err(format!("kei.mod:{}: unknown block `{kw}`", ln + 1)),
                        });
                        continue;
                    }
                    (kw, rest)
                }
            };
            let parts: Vec<&str> = rest.split_whitespace().collect();
            match kw {
                "module" if parts.len() == 1 => m.module = parts[0].to_string(),
                "kei" if parts.len() == 1 => m.kei = parts[0].to_string(),
                "require" if parts.len() == 2 => {
                    m.require.insert(parts[0].to_string(), parts[1].to_string());
                }
                "replace" if parts.len() == 3 && parts[1] == "=>" => {
                    m.replace.insert(parts[0].to_string(), parts[2].to_string());
                }
                _ => return Err(format!("kei.mod:{}: cannot parse `{}`", ln + 1, line)),
            }
        }
        if m.module.is_empty() {
            return Err("kei.mod: missing `module` line".into());
        }
        Ok(m)
    }

    pub fn render(&self) -> String {
        let mut s = format!("module {}\n\nkei {}\n", self.module, if self.kei.is_empty() { "0.1" } else { &self.kei });
        if !self.require.is_empty() {
            s.push_str("\nrequire (\n");
            for (k, v) in &self.require {
                s.push_str(&format!("\t{k} {v}\n"));
            }
            s.push_str(")\n");
        }
        if !self.replace.is_empty() {
            s.push_str("\nreplace (\n");
            for (k, v) in &self.replace {
                s.push_str(&format!("\t{k} => {v}\n"));
            }
            s.push_str(")\n");
        }
        s
    }
}

/// Parse `vMAJOR.MINOR.PATCH[-pre]` for ordering.
pub fn semver_key(v: &str) -> (u64, u64, u64, u8, String) {
    let v = v.trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (v, String::new()),
    };
    let mut it = core.split('.').map(|x| x.parse::<u64>().unwrap_or(0));
    let (a, b, c) = (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0));
    // a release sorts after any pre-release of the same core version
    (a, b, c, if pre.is_empty() { 1 } else { 0 }, pre)
}

pub fn is_semver_tag(t: &str) -> bool {
    let v = match t.strip_prefix('v') {
        Some(v) => v,
        None => return false,
    };
    let core = v.split('-').next().unwrap();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

pub fn kei_home() -> PathBuf {
    if let Ok(h) = std::env::var("KEI_HOME") {
        return PathBuf::from(h);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".kei")
}

fn git_url(module: &str) -> String {
    let base = std::env::var("KEI_GIT_BASE").unwrap_or_else(|_| "https://".into());
    format!("{base}{module}")
}

fn git(args: &[&str], dir: Option<&Path>) -> Result<String, String> {
    let mut c = Command::new("git");
    c.args(args);
    if let Some(d) = dir {
        c.current_dir(d);
    }
    c.env("GIT_TERMINAL_PROMPT", "0");
    let out = c.output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Resolve `latest` (or a branch name) to a concrete version: the highest
/// semver tag, or a pseudo-version of the default branch head.
pub fn resolve_version(module: &str, want: &str) -> Result<String, String> {
    let url = git_url(module);
    if want != "latest" && is_semver_tag(want) {
        return Ok(want.to_string());
    }
    if want == "latest" {
        let tags = git(&["ls-remote", "--tags", &url], None)?;
        let mut best: Option<String> = None;
        for line in tags.lines() {
            if let Some(r) = line.split('\t').nth(1) {
                let t = r.trim_start_matches("refs/tags/").trim_end_matches("^{}");
                if is_semver_tag(t) && !t.contains('-') && best.as_ref().map(|b| semver_key(t) > semver_key(b)).unwrap_or(true) {
                    best = Some(t.to_string());
                }
            }
        }
        if let Some(b) = best {
            return Ok(b);
        }
    }
    let rf = if want == "latest" { "HEAD" } else { want };
    let heads = git(&["ls-remote", &url, rf], None)?;
    let sha = heads.split_whitespace().next().ok_or_else(|| format!("{module}: no revision `{rf}`"))?;
    Ok(format!("v0.0.0-{}", &sha[..12.min(sha.len())]))
}

pub fn cache_dir(module: &str, version: &str) -> PathBuf {
    kei_home().join("pkg").join("mod").join(format!("{module}@{version}"))
}

/// Download a module version into the cache (no-op if present).
pub fn download(module: &str, version: &str) -> Result<PathBuf, String> {
    let dest = cache_dir(module, version);
    if dest.join(".kei-complete").exists() {
        return Ok(dest);
    }
    let tmp = kei_home().join("tmp").join(format!("{}-{}", module.replace('/', "_"), std::process::id()));
    std::fs::remove_dir_all(&tmp).ok();
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let url = git_url(module);
    let rev = match version.strip_prefix("v0.0.0-") {
        Some(sha) if sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit()) => sha.to_string(),
        _ => version.to_string(),
    };
    git(&["init", "-q"], Some(&tmp))?;
    git(&["remote", "add", "origin", &url], Some(&tmp))?;
    if git(&["fetch", "-q", "--depth", "1", "origin", &rev], Some(&tmp)).is_ok() {
        git(&["-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD"], Some(&tmp))?;
    } else {
        // short commit ids cannot be fetched directly: fetch everything, then check out
        git(&["fetch", "-q", "--tags", "origin"], Some(&tmp))?;
        git(&["-c", "advice.detachedHead=false", "checkout", "-q", &rev], Some(&tmp))?;
    }
    std::fs::remove_dir_all(tmp.join(".git")).ok();
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::remove_dir_all(&dest).ok();
    std::fs::rename(&tmp, &dest).map_err(|e| format!("cannot move module into cache: {e}"))?;
    std::fs::write(dest.join(".kei-complete"), "").ok();
    Ok(dest)
}

/// Content hash of a module directory: `.kei` files and `kei.mod`, sorted by path.
pub fn hash_dir(dir: &Path) -> String {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(d).map(|r| r.flatten().collect()).unwrap_or_default();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out);
            } else if name.ends_with(".kei") || name == "kei.mod" {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    let mut h = Sha256::new();
    for (rel, data) in files {
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update(&data);
        h.update([0u8]);
    }
    let digest = h.finalize();
    format!("h1:{}", digest.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

pub fn read_sum(root: &Path) -> BTreeMap<(String, String), String> {
    let mut m = BTreeMap::new();
    if let Ok(t) = std::fs::read_to_string(root.join("kei.sum")) {
        for line in t.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() == 3 {
                m.insert((p[0].to_string(), p[1].to_string()), p[2].to_string());
            }
        }
    }
    m
}

pub fn write_sum(root: &Path, sums: &BTreeMap<(String, String), String>) -> Result<(), String> {
    let mut s = String::new();
    for ((m, v), h) in sums {
        s.push_str(&format!("{m} {v} {h}\n"));
    }
    if s.is_empty() {
        std::fs::remove_file(root.join("kei.sum")).ok();
        return Ok(());
    }
    std::fs::write(root.join("kei.sum"), s).map_err(|e| e.to_string())
}

/// The module enclosing a path, if any: (root dir, parsed kei.mod).
pub fn find_module(start: &Path) -> Result<Option<(PathBuf, ModFile)>, String> {
    let mut dir = if start.is_dir() { start.to_path_buf() } else { start.parent().map(|p| p.to_path_buf()).unwrap_or_default() };
    if dir.as_os_str().is_empty() {
        dir = PathBuf::from(".");
    }
    let mut dir = std::fs::canonicalize(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    loop {
        let f = dir.join("kei.mod");
        if f.exists() {
            let text = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
            return Ok(Some((dir, ModFile::parse(&text)?)));
        }
        if !dir.pop() {
            return Ok(None);
        }
    }
}

/// Where each required module's sources are, after Minimal Version Selection.
#[derive(Debug, Clone, Default)]
pub struct BuildList {
    /// module path -> (version, directory)
    pub modules: BTreeMap<String, (String, PathBuf)>,
}

/// Compute the build list. With `fetch`, missing modules are downloaded;
/// otherwise they must already be in the cache. Verifies hashes against kei.sum
/// unless `update_sum` is set, in which case new hashes are recorded.
pub fn build_list(root: &Path, m: &ModFile, fetch: bool, update_sum: bool) -> Result<BuildList, String> {
    let mut sums = read_sum(root);
    let mut selected: BTreeMap<String, String> = BTreeMap::new();
    let mut queue: Vec<(String, String)> = m.require.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut dirs: HashMap<(String, String), PathBuf> = HashMap::new();
    while let Some((module, version)) = queue.pop() {
        if let Some(cur) = selected.get(&module) {
            if semver_key(cur) >= semver_key(&version) {
                continue;
            }
        }
        selected.insert(module.clone(), version.clone());
        let dir = if let Some(r) = m.replace.get(&module) {
            let p = root.join(r);
            std::fs::canonicalize(&p).map_err(|e| format!("replace {module} => {r}: {e}"))?
        } else {
            let d = cache_dir(&module, &version);
            if !d.join(".kei-complete").exists() {
                if !fetch {
                    return Err(format!("module {module}@{version} is not downloaded; run `kei mod download`"));
                }
                download(&module, &version)?;
            }
            let h = hash_dir(&d);
            let key = (module.clone(), version.clone());
            match sums.get(&key) {
                Some(expected) if *expected != h => {
                    return Err(format!("checksum mismatch for {module}@{version}\n  kei.sum:    {expected}\n  actual:     {h}\nthe module content differs from the recorded checksum (tampered cache or a moved tag)"));
                }
                Some(_) => {}
                None => {
                    if update_sum {
                        sums.insert(key, h);
                    } else {
                        return Err(format!("missing kei.sum entry for {module}@{version}; run `kei mod tidy`"));
                    }
                }
            }
            d
        };
        dirs.insert((module.clone(), version.clone()), dir.clone());
        if let Ok(t) = std::fs::read_to_string(dir.join("kei.mod")) {
            let dm = ModFile::parse(&t)?;
            for (k, v) in dm.require {
                queue.push((k, v));
            }
        }
    }
    if update_sum {
        // drop sums for versions no longer selected
        sums.retain(|(m, v), _| selected.get(m) == Some(v));
        write_sum(root, &sums)?;
    }
    let mut bl = BuildList::default();
    for (m, v) in selected {
        let d = dirs.get(&(m.clone(), v.clone())).cloned().unwrap_or_else(|| cache_dir(&m, &v));
        bl.modules.insert(m, (v, d));
    }
    Ok(bl)
}

/// Where the sources of an import path live.
pub enum PkgSource {
    Std(Vec<(String, String)>),
    Dir(PathBuf),
}

pub fn locate(import: &str, root: Option<&(PathBuf, ModFile)>, bl: &BuildList) -> Option<PkgSource> {
    if import == "std" || import.starts_with("std/") {
        let files: Vec<(String, String)> =
            STD.iter().filter(|(p, _, _)| *p == import).map(|(p, f, c)| (format!("<{p}>/{f}"), c.to_string())).collect();
        return if files.is_empty() { None } else { Some(PkgSource::Std(files)) };
    }
    if let Some((dir, m)) = root {
        if import == m.module {
            return Some(PkgSource::Dir(dir.clone()));
        }
        if let Some(rest) = import.strip_prefix(&format!("{}/", m.module)) {
            return Some(PkgSource::Dir(dir.join(rest)));
        }
    }
    let mut best: Option<(&String, &PathBuf)> = None;
    for (m, (_, d)) in &bl.modules {
        if (import == m || import.starts_with(&format!("{m}/"))) && best.map(|b| m.len() > b.0.len()).unwrap_or(true) {
            best = Some((m, d));
        }
    }
    let (m, d) = best?;
    let rest = import[m.len()..].trim_start_matches('/');
    Some(PkgSource::Dir(if rest.is_empty() { d.clone() } else { d.join(rest) }))
}

/// All `.kei` files directly in a directory, sorted.
pub fn package_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "kei").unwrap_or(false)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The module that provides an import path that is not std and not local.
pub fn module_of_import<'a>(import: &str, known: impl Iterator<Item = &'a String>) -> Option<String> {
    let mut best: Option<String> = None;
    for m in known {
        if (import == m || import.starts_with(&format!("{m}/"))) && best.as_ref().map(|b| m.len() > b.len()).unwrap_or(true) {
            best = Some(m.clone());
        }
    }
    best.or_else(|| {
        // default guess: host/owner/repo
        let parts: Vec<&str> = import.split('/').collect();
        if parts.len() >= 3 && parts[0].contains('.') {
            Some(parts[..3].join("/"))
        } else {
            None
        }
    })
}
