//! `kei review`: what a human has to read in a change, and what the machine
//! has already checked (roadmap X8, ADR 0011).
//!
//! The certificates of the changed packages are computed on the working tree
//! and on the merge base with `--base`, and every difference is sorted into
//! two groups:
//!
//! - **read these**: changed or new contracts of the package interface,
//!   changed definitions (`spec fn` and expression functions) that give those
//!   contracts their meaning (with the contracts that use them), removed interface functions, lowered assurance,
//!   new escapes and trusted externs, changed code that is not proved, and
//!   a changed `kei spec-lock` record (`kei.spec`);
//! - **machine-checked**: proved implementation changes under an unchanged
//!   contract that decides the result (`determined` in the certificate), and
//!   changes to proved private helpers that reach no interface function
//!   whose contract leaves the result open (ADR 0053). A changed body that
//!   takes a capability, or whose contract leaves the result open, is for a
//!   human: the proof cannot show that its behaviour stayed the same.
//!
//! The interface of a package is its `pub` functions, or every function when
//! nothing is `pub` (a program's contracts are its specification).

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "usage: kei review [--base REF] [--markdown | --json] [PATH...]
  compares the certificates of the changed packages (or of PATH...) with the merge base
  of REF (default origin/main, else main) and lists what a human has to read";

struct Opts {
    base: Option<String>,
    markdown: bool,
    json: bool,
    paths: Vec<String>,
}

pub fn cmd(args: &[String]) -> i32 {
    let mut o = Opts { base: None, markdown: false, json: false, paths: vec![] };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--base" => {
                i += 1;
                match args.get(i) {
                    Some(b) if !b.starts_with('-') => o.base = Some(b.clone()),
                    _ => {
                        eprintln!("{USAGE}");
                        return 2;
                    }
                }
            }
            "--markdown" => o.markdown = true,
            "--json" => o.json = true,
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return 0;
            }
            a if a.starts_with('-') => {
                eprintln!("unknown flag {a}\n\n{USAGE}");
                return 2;
            }
            a => o.paths.push(a.trim_end_matches('/').to_string()),
        }
        i += 1;
    }
    match run(&o) {
        Ok(r) => {
            if o.json {
                println!("{}", serde_json::to_string_pretty(&r.to_json()).unwrap());
            } else if o.markdown {
                print!("{}", r.markdown());
            } else {
                eprint!("{}", r.text());
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").args(args).current_dir(dir).output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Removes the temporary worktree of the base even when the review fails.
struct Worktree {
    repo: PathBuf,
    dir: PathBuf,
}

impl Drop for Worktree {
    fn drop(&mut self) {
        let d = self.dir.display().to_string();
        let _ = git(&self.repo, &["worktree", "remove", "--force", &d]);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn run(o: &Opts) -> Result<Review, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = PathBuf::from(git(&cwd, &["rev-parse", "--show-toplevel"])?.trim());
    if std::fs::canonicalize(&root).ok() != std::fs::canonicalize(&cwd).ok() {
        return Err(format!("run kei review from the top of the repository ({})", root.display()));
    }
    let base_ref = match &o.base {
        Some(b) => b.clone(),
        None if git(&root, &["rev-parse", "--verify", "--quiet", "origin/main"]).is_ok() => "origin/main".into(),
        None => "main".into(),
    };
    let base = git(&root, &["merge-base", "HEAD", &base_ref])?.trim().to_string();
    let files = changed_files(&root, &base)?;
    let pkgs = if o.paths.is_empty() { changed_packages(&files, &root)? } else { o.paths.clone() };
    let tmp = std::env::temp_dir().join(format!("kei-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    git(&root, &["worktree", "add", "--detach", "--quiet", &tmp.display().to_string(), &base])?;
    let wt = Worktree { repo: root.clone(), dir: tmp };
    let mut r = Review { base_ref, base: base.chars().take(12).collect(), packages: pkgs.clone(), read: vec![], checked: vec![] };
    for p in &pkgs {
        let new = cert(&root, p);
        let old = if wt.dir.join(p).exists() { cert(&wt.dir, p) } else { None };
        compare(p, old.as_ref(), new.as_ref(), &mut r);
    }
    spec_locks(&root, &base, &files, &mut r);
    Ok(r)
}

/// Packages that contain a `.kei` file changed since `base` (committed,
/// staged, unstaged or untracked). A directory of separate programs (more
/// than one `fn main`) is reviewed file by file.
fn changed_files(root: &Path, base: &str) -> Result<BTreeSet<String>, String> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for l in git(root, &["diff", "--name-only", base])?.lines() {
        files.insert(l.to_string());
    }
    for l in git(root, &["ls-files", "--others", "--exclude-standard"])?.lines() {
        files.insert(l.to_string());
    }
    Ok(files)
}

/// A changed `kei spec-lock` record (roadmap X5, ADR 0042): `kei verify`
/// accepts whatever contracts the record holds, so a change to it is a
/// change to what is frozen, and a human must read it.
fn spec_locks(root: &Path, base: &str, files: &BTreeSet<String>, r: &mut Review) {
    for f in files {
        let p = Path::new(f);
        let kei_then = |k: &Path| git(root, &["cat-file", "-e", &format!("{base}:{}", k.display())]).is_ok();
        let pkg = if p.file_name().is_some_and(|n| n == "kei.spec") {
            p.parent().map(|d| d.display().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| ".".into())
        } else if p.extension().is_some_and(|e| e == "spec")
            && (root.join(p.with_extension("kei")).exists() || kei_then(&p.with_extension("kei")))
        {
            p.with_extension("kei").display().to_string()
        } else {
            continue;
        };
        let new = std::fs::read_to_string(root.join(p)).unwrap_or_default();
        let old = git(root, &["show", &format!("{base}:{f}")]).unwrap_or_default();
        if new == old {
            continue;
        }
        let note = match (old.is_empty(), new.is_empty()) {
            (true, _) => format!("`{f}` was added: from now on these contracts are frozen; check that they are the intended ones"),
            (_, true) => format!("`{f}` was removed: the contracts are no longer frozen"),
            _ => format!("`{f}` changed: the frozen contracts were changed, which `kei spec-lock` should do only after a human review"),
        };
        let diff = record_diff(&old, &new);
        r.read.push(Item {
            kind: "spec_lock_changed",
            title: "Frozen contracts changed".into(),
            pkg: pkg.clone(),
            name: String::new(),
            level: String::new(),
            diff,
            note,
        });
        if !r.packages.contains(&pkg) {
            r.packages.push(pkg);
        }
    }
}

/// The entries of two records that differ, by name: what was frozen before
/// (`-`) and after (`+`). A record that does not parse is shown whole.
fn record_diff(old: &str, new: &str) -> Vec<String> {
    let entries = |t: &str| -> Option<BTreeMap<String, Vec<String>>> {
        if t.is_empty() {
            return Some(BTreeMap::new());
        }
        let v: Value = serde_json::from_str(t).ok()?;
        let mut m = BTreeMap::new();
        for g in ["functions", "definitions", "types"] {
            for it in v[g].as_array()? {
                let mut text = vec![format!("{} (hash {})", it["name"].as_str()?, it["hash"].as_str().unwrap_or("?"))];
                text.extend(strs(&it["text"]).into_iter().map(|l| format!("    {l}")));
                m.insert(it["name"].as_str()?.to_string(), text);
            }
        }
        Some(m)
    };
    let (Some(a), Some(b)) = (entries(old), entries(new)) else {
        let lines = |t: &str| t.lines().map(|l| l.to_string()).collect::<Vec<_>>();
        return minus(&lines(old)).into_iter().chain(plus(&lines(new))).take(400).collect();
    };
    let mut out = vec![];
    let names: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for n in names {
        match (a.get(n), b.get(n)) {
            (Some(x), Some(y)) if x == y => {}
            (x, y) => {
                out.extend(x.map(|x| minus(x)).unwrap_or_default());
                out.extend(y.map(|y| plus(y)).unwrap_or_default());
            }
        }
    }
    out
}

fn changed_packages(files: &BTreeSet<String>, root: &Path) -> Result<Vec<String>, String> {
    let mut pkgs = BTreeSet::new();
    for f in files.iter().filter(|f| f.ends_with(".kei")) {
        let dir = Path::new(f).parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let mains = std::fs::read_dir(root.join(&dir))
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x == "kei"))
                    .filter(|e| std::fs::read_to_string(e.path()).unwrap_or_default().contains("fn main("))
                    .count()
            })
            .unwrap_or(0);
        let d = dir.display().to_string();
        pkgs.insert(if mains > 1 || d.is_empty() { f.clone() } else { d });
    }
    Ok(pkgs.into_iter().collect())
}

/// The certificate of `pkg` as seen from `dir`, or None when it does not
/// load (missing, syntax or type errors).
fn cert(dir: &Path, pkg: &str) -> Option<Value> {
    let exe = std::env::current_exe().ok()?;
    let out = Command::new(exe).args(["cert", pkg]).current_dir(dir).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

struct Item {
    kind: &'static str,
    title: String,
    pkg: String,
    name: String,
    level: String,
    /// lines prefixed with ' ', '-' or '+'
    diff: Vec<String>,
    note: String,
}

struct Review {
    base_ref: String,
    base: String,
    packages: Vec<String>,
    read: Vec<Item>,
    checked: Vec<Item>,
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// The name of a `trusted_externs` entry: `{"name", "evidence"}` since
/// roadmap V9, a bare string in older certificates.
pub fn extern_name(e: &Value) -> &str {
    e.as_str().or_else(|| e["name"].as_str()).unwrap_or("")
}

/// Assurance levels from strongest to weakest. A proof in Lean (V6) ranks
/// below the solver's: its trusted base adds Lean and Kei's translation of
/// the obligation, so `kei cert --diff` reports proved → proved(lean) as a drop.
pub fn level_rank(l: &str) -> u8 {
    match l {
        "proved+tested" => 6,
        "proved" => 5,
        "proved(lean)+tested" => 4,
        "proved(lean)" => 3,
        "tested" => 2,
        "unverified" => 1,
        _ => 0,
    }
}

fn proved(l: &str) -> bool {
    level_rank(l) >= 3
}

/// Line diff of two short texts (longest common subsequence).
fn line_diff(a: &[String], b: &[String]) -> Vec<String> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if a[i] == b[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            out.push(format!(" {}", a[i]));
            i += 1;
            j += 1;
        } else if i < n && (j == m || t[i + 1][j] >= t[i][j + 1]) {
            out.push(format!("-{}", a[i]));
            i += 1;
        } else {
            out.push(format!("+{}", b[j]));
            j += 1;
        }
    }
    out
}

fn plus(lines: &[String]) -> Vec<String> {
    lines.iter().map(|l| format!("+{l}")).collect()
}

fn minus(lines: &[String]) -> Vec<String> {
    lines.iter().map(|l| format!("-{l}")).collect()
}

fn index(c: Option<&Value>, key: &str) -> BTreeMap<String, Value> {
    c.and_then(|c| c[key].as_array())
        .map(|a| a.iter().map(|f| (f["name"].as_str().unwrap_or("").to_string(), f.clone())).collect())
        .unwrap_or_default()
}

fn compare(pkg: &str, old: Option<&Value>, new: Option<&Value>, r: &mut Review) {
    let item = |kind, title: &str, name: &str, level: &str, diff: Vec<String>, note: String| Item {
        kind,
        title: title.to_string(),
        pkg: pkg.to_string(),
        name: name.to_string(),
        level: level.to_string(),
        diff,
        note,
    };
    let Some(new) = new else {
        if old.is_some() {
            r.read.push(item(
                "package_broken",
                "Package no longer loads",
                "",
                "",
                vec![],
                format!("`kei cert {pkg}` produced no certificate; run `kei check {pkg}`"),
            ));
        }
        return;
    };
    let (ofns, nfns) = (index(old, "functions"), index(Some(new), "functions"));
    let (odefs, ndefs) = (index(old, "definitions"), index(Some(new), "definitions"));
    let any_pub = nfns.values().chain(ofns.values()).chain(ndefs.values()).chain(odefs.values()).any(|f| f["public"] == true);
    // a comparison generated from a type's structure (ADR 0052) is a helper:
    // its contract only restates the operator
    let interface = |f: &Value| f["generated"] != true && (!any_pub || f["public"] == true);
    // the contract leaves what callers observe open (ADR 0053); certificates
    // from before it carry no `determined` and keep the old reading
    let open = |f: &Value| f["determined"] == false;
    // which interface contracts rely on each definition
    let mut users: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, f) in nfns.iter().chain(ofns.iter()) {
        if interface(f) {
            for u in strs(&f["contract"]["uses"]) {
                let v = users.entry(u).or_default();
                if !v.contains(n) {
                    v.push(n.clone());
                }
            }
        }
    }
    for (n, d) in &ndefs {
        let text = strs(&d["text"]);
        match odefs.get(n) {
            Some(o) if o["hash"] != d["hash"] => {
                let used = users.get(n).cloned().unwrap_or_default();
                let diff = line_diff(&strs(&o["text"]), &text);
                if interface(d) && any_pub || !used.is_empty() {
                    let note = if used.is_empty() {
                        "public definition".to_string()
                    } else {
                        format!("gives meaning to the contract of {}", used.iter().map(|u| format!("`{u}`")).collect::<Vec<_>>().join(", "))
                    };
                    r.read.push(item("definition_changed", "Definition changed", n, "", diff, note));
                } else {
                    r.checked.push(item(
                        "definition_changed",
                        "helper definition changed (no interface contract uses it)",
                        n,
                        "",
                        diff,
                        String::new(),
                    ));
                }
            }
            None if interface(d) && any_pub => {
                r.read.push(item("definition_added", "New public definition", n, "", plus(&text), String::new()))
            }
            _ => {}
        }
    }
    for (n, o) in &odefs {
        if !ndefs.contains_key(n) && interface(o) && any_pub {
            r.read.push(item("definition_removed", "Public definition removed", n, "", minus(&strs(&o["text"])), String::new()));
        }
    }
    // ADR 0053: a proved body under an unchanged contract is machine-checked
    // only where the contract decides what callers observe. Each interface
    // function whose contract leaves the outcome open (or that acts on the
    // outside world) is told about every changed helper it reaches.
    let mut callers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, f) in &nfns {
        for c in strs(&f["calls"]) {
            callers.entry(c).or_default().push(n.clone());
        }
    }
    let open_users = |helper: &str| -> Vec<String> {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut todo = vec![helper.to_string()];
        while let Some(x) = todo.pop() {
            for c in callers.get(&x).into_iter().flatten() {
                if seen.insert(c.clone()) {
                    todo.push(c.clone());
                }
            }
        }
        seen.into_iter().filter(|u| nfns.get(u).is_some_and(|f| interface(f) && open(f))).collect()
    };
    let names = |v: &[String]| v.iter().map(|u| format!("`{u}`")).collect::<Vec<_>>().join(", ");
    let helper_item = |r: &mut Review, kind: &'static str, done: &str, n: &str, level: &str, diff: Vec<String>| {
        let users = open_users(n);
        if users.is_empty() {
            r.checked.push(item(kind, done, n, level, diff, String::new()));
        } else {
            r.read.push(item(
                "helper_open",
                "Helper changed under contracts that do not decide the outcome",
                n,
                level,
                diff,
                format!("reached from {}, whose contracts allow other behaviour: read what changed", names(&users)),
            ));
        }
    };
    for (n, f) in &nfns {
        let level = f["level"].as_str().unwrap_or("").to_string();
        let text = strs(&f["contract"]["text"]);
        // an example's body is what it states (ADR 0038): always for a human
        let example = f["kind"] == "example";
        // `declassify` makes a secret public: always for a human (ADR 0064)
        let lines =
            |f: &serde_json::Value| -> Vec<u64> { f["declassifies"].as_array().into_iter().flatten().filter_map(|l| l.as_u64()).collect() };
        let (nd, od) = (lines(f), ofns.get(n).map(lines).unwrap_or_default());
        if nd.len() > od.len() {
            let at = nd.iter().map(|l| format!("line {l}")).collect::<Vec<_>>().join(", ");
            r.read.push(item(
                "declassify_added",
                "Makes a secret value public",
                n,
                &level,
                vec![],
                format!("`declassify` at {at}: check that each value is public by design"),
            ));
        } else if !nd.is_empty() && ofns.get(n).is_some_and(|o| o["body_hash"] != f["body_hash"]) {
            // the same number of `declassify`, but what they make public may differ
            let at = nd.iter().map(|l| format!("line {l}")).collect::<Vec<_>>().join(", ");
            r.read.push(item(
                "declassify_changed",
                "Changed a function that makes a secret value public",
                n,
                &level,
                vec![],
                format!("`declassify` at {at}: check that each value is still public by design"),
            ));
        }
        let Some(o) = ofns.get(n) else {
            if example {
                r.read.push(item("added", "New example: check it states what you intend", n, &level, plus(&text), String::new()));
            } else if n.starts_with("__showc<") {
                // a type turned into text for the first time (ADR 0063)
                r.read.push(item(
                    "shown",
                    "A type is now shown with `to_str`: check that it holds no secret",
                    n,
                    &level,
                    vec![],
                    String::new(),
                ));
            } else if interface(f) {
                r.read.push(item("added", "New function: read its contract", n, &level, plus(&text), String::new()));
            } else if proved(&level) {
                r.checked.push(item("added", "new helper, proved", n, &level, vec![], String::new()));
            } else {
                r.read.push(item("not_proved", "New helper is not proved", n, &level, plus(&text), String::new()));
            }
            continue;
        };
        let olevel = o["level"].as_str().unwrap_or("");
        let contract_changed = o["contract"]["hash"] != f["contract"]["hash"];
        let body_changed = o["body_hash"] != f["body_hash"];
        if level_rank(&level) < level_rank(olevel) {
            r.read.push(item("level_lowered", &format!("Assurance lowered: {olevel} -> {level}"), n, &level, vec![], String::new()));
        }
        // more capabilities: the function can touch more of the outside world
        // (ADR 0029), even when it is proved
        let (ocaps, ncaps) = (strs(&o["capabilities"]), strs(&f["capabilities"]));
        let added: Vec<String> = ncaps.iter().filter(|c| !ocaps.contains(c) && !ocaps.iter().any(|x| x == "Io")).cloned().collect();
        if !o["capabilities"].is_null() && !added.is_empty() {
            r.read.push(item("capabilities_added", &format!("Capabilities added: {}", added.join(", ")), n, &level, vec![], String::new()));
        }
        if contract_changed {
            let diff = line_diff(&strs(&o["contract"]["text"]), &text);
            if example {
                r.read.push(item("contract_changed", "Example changed", n, &level, diff, String::new()));
            } else if interface(f) {
                r.read.push(item("contract_changed", "Contract changed", n, &level, diff, String::new()));
            } else if proved(&level) {
                helper_item(r, "contract_changed", "helper contract changed, callers re-proved", n, &level, diff);
            } else {
                r.read.push(item(
                    "contract_changed",
                    "Helper contract changed and the helper is not proved",
                    n,
                    &level,
                    diff,
                    String::new(),
                ));
            }
        }
        if body_changed && !contract_changed {
            let caps = strs(&f["capabilities"]);
            if !proved(&level) {
                r.read.push(item("not_proved", "Implementation changed and is not proved", n, &level, vec![], String::new()));
            } else if !interface(f) {
                helper_item(r, "body_changed", "implementation changed, contract unchanged", n, &level, vec![]);
            } else if !caps.is_empty() {
                r.read.push(item(
                    "io_changed",
                    "Implementation changed where it acts on the outside world",
                    n,
                    &level,
                    vec![],
                    format!("it takes {}; no contract describes what it does with them: read the body", caps.join(", ")),
                ));
            } else if open(f) {
                r.read.push(item(
                    "behavior_open",
                    "Implementation changed where the contract does not decide the result",
                    n,
                    &level,
                    vec![],
                    "the contract allows more than one outcome for some input: read the body, or strengthen the ensures".into(),
                ));
            } else {
                r.checked.push(item("body_changed", "implementation changed, contract unchanged", n, &level, vec![], String::new()));
            }
        }
    }
    for (n, o) in &ofns {
        if !nfns.contains_key(n) {
            let level = o["level"].as_str().unwrap_or("");
            if interface(o) {
                r.read.push(item("removed", "Function removed", n, level, minus(&strs(&o["contract"]["text"])), String::new()));
            } else {
                r.checked.push(item("removed", "helper removed (callers re-proved)", n, level, vec![], String::new()));
            }
        }
    }
    let list = |c: Option<&Value>, key: &str, f: &dyn Fn(&Value) -> String| -> BTreeSet<String> {
        c.and_then(|c| c[key].as_array()).map(|a| a.iter().map(f).collect()).unwrap_or_default()
    };
    let esc = |e: &Value| format!("{} {}", e["kind"].as_str().unwrap_or(""), e["name"].as_str().unwrap_or(""));
    let ext = |e: &Value| extern_name(e).to_string();
    let oesc = list(old, "escapes", &esc);
    for e in list(Some(new), "escapes", &esc).difference(&oesc) {
        r.read.push(item("escape_added", "New escape hatch", e, "", vec![], "lowers the guarantee: check that it is needed".into()));
    }
    // a protocol whose invariants were proved (or fully explored) and no
    // longer are (ADR 0054)
    let passur = |c: Option<&Value>| -> BTreeMap<String, String> {
        c.and_then(|c| c["protocols"].as_array())
            .map(|a| {
                a.iter()
                    .map(|p| (p["name"].as_str().unwrap_or("").to_string(), p["assurance"].as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let npa = passur(Some(new));
    for (n, a) in passur(old) {
        let b = npa.get(&n).cloned().unwrap_or_default();
        if !a.is_empty() && crate::protocols::assurance_rank(&b) < crate::protocols::assurance_rank(&a) {
            r.read.push(item(
                "protocol_assurance_lowered",
                &format!("Protocol assurance lowered: {a} -> {b}"),
                &n,
                "",
                vec![],
                "its invariants (which its actions and actors assume) are now known to hold in fewer states".into(),
            ));
        }
    }
    let oext = list(old, "trusted_externs", &ext);
    for e in list(Some(new), "trusted_externs", &ext).difference(&oext) {
        r.read.push(item("extern_added", "New trusted extern", e, "", vec![], "its contract is trusted, not proved".into()));
    }
}

impl Review {
    fn to_json(&self) -> Value {
        let it = |v: &[Item]| -> Vec<Value> {
            v.iter()
                .map(|i| {
                    json!({"kind": i.kind, "title": i.title, "package": i.pkg, "name": i.name, "level": i.level,
                           "diff": i.diff, "note": i.note})
                })
                .collect()
        };
        json!({"base_ref": self.base_ref, "base": self.base, "packages": self.packages,
               "read": it(&self.read), "machine_checked": it(&self.checked)})
    }

    fn summary(&self) -> String {
        if self.packages.is_empty() {
            // an empty review must not read as "all clear" for the files it does not cover
            return format!("No Kei package changed against {} at {}; kei review does not cover other files", self.base_ref, self.base);
        }
        let n = self.read.len();
        let head = match n {
            0 => "Nothing needs a human".to_string(),
            1 => "1 item needs a human".to_string(),
            _ => format!("{n} items need a human"),
        };
        format!(
            "{head}; {} change{} machine-checked (base {} at {}, {} package{})",
            self.checked.len(),
            if self.checked.len() == 1 { " is" } else { "s are" },
            self.base_ref,
            self.base,
            self.packages.len(),
            if self.packages.len() == 1 { "" } else { "s" }
        )
    }

    fn markdown(&self) -> String {
        let mut o = format!("## kei review\n\n**{}.**\n\n", self.summary());
        if !self.read.is_empty() {
            o.push_str("### Read these\n\n");
            for (k, i) in self.read.iter().enumerate() {
                let what = if i.name.is_empty() { format!("`{}`", i.pkg) } else { format!("`{}` in `{}`", i.name, i.pkg) };
                let level = if i.level.is_empty() { String::new() } else { format!(" ({})", i.level) };
                o.push_str(&format!("{}. **{}**: {what}{level}\n", k + 1, i.title));
                if !i.note.is_empty() {
                    o.push_str(&format!("   {}\n", i.note));
                }
                if !i.diff.is_empty() {
                    o.push_str("   ```diff\n");
                    for l in &i.diff {
                        o.push_str(&format!("   {l}\n"));
                    }
                    o.push_str("   ```\n");
                }
            }
            o.push('\n');
        }
        if !self.checked.is_empty() {
            o.push_str("### Machine-checked: no need to read\n\n| Function | Change | Level |\n|---|---|---|\n");
            for i in &self.checked {
                o.push_str(&format!(
                    "| `{}` (`{}`) | {} | {} |\n",
                    i.name,
                    i.pkg,
                    i.title,
                    if i.level.is_empty() { "-" } else { &i.level }
                ));
            }
            o.push('\n');
        }
        o
    }

    fn text(&self) -> String {
        let mut o = format!("{}\n", self.summary());
        if !self.read.is_empty() {
            o.push_str("\nread these:\n");
            for i in &self.read {
                let level = if i.level.is_empty() { String::new() } else { format!(" [{}]", i.level) };
                o.push_str(&format!("  {}: {} ({}){level}\n", i.title, i.name, i.pkg));
                if !i.note.is_empty() {
                    o.push_str(&format!("    {}\n", i.note));
                }
                for l in &i.diff {
                    o.push_str(&format!("    {l}\n"));
                }
            }
        }
        if !self.checked.is_empty() {
            o.push_str("\nmachine-checked (no need to read):\n");
            for i in &self.checked {
                o.push_str(&format!("  {} ({}): {} [{}]\n", i.name, i.pkg, i.title, i.level));
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_diff_keeps_common_lines() {
        let a: Vec<String> =
            ["fn f(x: Int) -> Int", "    requires x > 0", "    ensures result > x"].iter().map(|s| s.to_string()).collect();
        let b: Vec<String> = ["fn f(x: Int) -> Int", "    ensures result >= x"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            line_diff(&a, &b),
            vec![" fn f(x: Int) -> Int", "-    requires x > 0", "-    ensures result > x", "+    ensures result >= x"]
        );
    }
}
