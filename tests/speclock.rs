//! Roadmap X5: `kei spec-lock` freezes contracts. While `kei.spec` exists,
//! every command that loads the package stops on a changed contract,
//! example, definition or public type (K0604); implementations and proofs
//! stay free to change (ADR 0042).

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn kei(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(dir).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([&["-c", "user.name=t", "-c", "user.email=t@example.com"], args].concat())
        .current_dir(dir)
        .output()
        .expect("run git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

const LIB: &str = r#"pub struct Range { lo: Int, hi: Int }

spec fn below(xs: [Int], m: Int) -> Bool {
    return forall i in 0..len(xs): xs[i] <= m
}

pub fn is_small(x: Int) -> Bool {
    return 0 <= x && x < 10
}

pub fn max_of(xs: [Int]) -> Int
    requires len(xs) > 0
    ensures below(xs, result)
    ensures exists i in 0..len(xs): xs[i] == result
{
    var best = xs[0]
    var i = 1
    while i < len(xs)
        invariant 1 <= i && i <= len(xs)
        invariant forall j in 0..i: xs[j] <= best
        invariant exists j in 0..i: xs[j] == best
        decreases len(xs) - i
    {
        if xs[i] > best {
            best = xs[i]
        }
        i = i + 1
    }
    return best
}

pub fn small_count(xs: [Int]) -> Int
    ensures 0 <= result && result <= len(xs)
{
    var n = 0
    var i = 0
    while i < len(xs)
        invariant 0 <= i && i <= len(xs) && 0 <= n && n <= i
        decreases len(xs) - i
    {
        if is_small(xs[i]) {
            n = n + 1
        }
        i = i + 1
    }
    return n
}

example biggest {
    assert max_of([3, 9, 4]) == 9
}
"#;

struct Pkg {
    dir: PathBuf,
}

impl Pkg {
    fn new(tag: &str) -> Pkg {
        let dir = std::env::temp_dir().join(format!("kei-speclock-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        std::fs::write(dir.join("kei.mod"), "module example.com/t\n").unwrap();
        std::fs::write(dir.join("lib/lib.kei"), LIB).unwrap();
        Pkg { dir }
    }
    fn edit(&self, from: &str, to: &str) {
        let f = self.dir.join("lib/lib.kei");
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(s.contains(from), "{from:?} not in the source");
        std::fs::write(&f, s.replacen(from, to, 1)).unwrap();
    }
    fn reset(&self) {
        std::fs::write(self.dir.join("lib/lib.kei"), LIB).unwrap();
    }
    fn check(&self) -> (i32, Value) {
        let (code, out, _) = kei(&self.dir, &["check", "lib", "--json"]);
        (code, serde_json::from_str(&out).unwrap())
    }
}

impl Drop for Pkg {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn messages(v: &Value) -> Vec<String> {
    v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| format!("{} {}", d["code"].as_str().unwrap(), d["message"].as_str().unwrap()))
        .collect()
}

#[test]
fn locked_contracts_stop_every_command_until_a_human_relocks() {
    let p = Pkg::new("main");
    let (code, out, err) = kei(&p.dir, &["spec-lock", "lib", "--json"]);
    assert_eq!(code, 0, "{err}");
    let r: Value = serde_json::from_str(&out).unwrap();
    // max_of, small_count, is_small and the example; `below`, which a
    // contract uses; the public struct
    assert_eq!((r["functions"].as_u64(), r["definitions"].as_u64(), r["types"].as_u64()), (Some(4), Some(1), Some(1)), "{r}");
    let lock: Value = serde_json::from_str(&std::fs::read_to_string(p.dir.join("lib/kei.spec")).unwrap()).unwrap();
    assert_eq!(lock["kei_spec_version"], 1);
    let (code, _, err) = kei(&p.dir, &["verify", "lib", "--strict"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = kei(&p.dir, &["cert", "lib"]);
    assert_eq!(code, 0);
    let c: Value = serde_json::from_str(&out).unwrap();
    assert!(c["spec_lock"]["file"].as_str().unwrap().ends_with("kei.spec") && c["spec_lock"]["hash"].is_string(), "{c}");

    // implementation and proof changes are free
    for (from, to) in [
        (
            "        if xs[i] > best {\n            best = xs[i]\n        }\n",
            "        if xs[i] >= best {\n            best = xs[i]\n        }\n",
        ),
        ("    return best\n", "    assert below(xs, best)\n    return best\n"),
        ("example biggest", "fn helper(x: Int) -> Int {\n    return x\n}\n\nexample biggest"),
        ("pub fn small_count(xs: [Int]) -> Int\n", "pub fn small_count(xs: [Int]) -> Int\n    decreases 0\n"),
    ] {
        p.reset();
        p.edit(from, to);
        let (code, v) = p.check();
        assert_eq!(code, 0, "{to}: {v}");
    }

    // what is promised is not
    for (from, to, want) in [
        ("    ensures exists i in 0..len(xs): xs[i] == result\n", "", "the contract of `max_of` differs"),
        (
            "    return forall i in 0..len(xs): xs[i] <= m",
            "    return forall i in 0..len(xs): xs[i] < m + 1",
            "the definition of `below` differs",
        ),
        ("assert max_of([3, 9, 4]) == 9", "assert max_of([3, 9, 4]) >= 4", "the contract of `biggest` differs"),
        ("pub struct Range { lo: Int, hi: Int }", "pub struct Range { lo: Int, hi: Int, step: Int }", "the type of `Range` differs"),
        ("example biggest", "pub fn extra() -> Int {\n    return 1\n}\n\nexample biggest", "`extra` is not in"),
        // a body that is one `return` is what the function means
        ("    return 0 <= x && x < 10", "    return 0 <= x && x < 11", "the contract of `is_small` differs"),
        ("pub fn small_count", "fn small_count", "`small_count` is frozen in"),
    ] {
        p.reset();
        p.edit(from, to);
        let (code, v) = p.check();
        assert_eq!(code, 1, "{to}: {v}");
        let m = messages(&v);
        assert!(m.iter().any(|x| x.starts_with("K0604") && x.contains(want)), "{want}: {m:?}");
        let d = &v["diagnostics"][0];
        assert!(d["hint"].as_str().unwrap().contains("ask a human"), "{d}");
        // verify, test, build and cert stop the same way
        for cmd in ["verify", "test", "cert"] {
            let (code, _, err) = kei(&p.dir, &[cmd, "lib"]);
            assert_eq!(code, 1, "{cmd}: {err}");
        }
    }

    // a human accepts the change by locking again
    let (code, _, err) = kei(&p.dir, &["spec-lock", "lib"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("accepted: `small_count` is frozen in"), "{err}");
    let (code, v) = p.check();
    assert_eq!(code, 0, "{v}");
}

#[test]
fn a_damaged_record_is_an_error_not_an_unlocked_package() {
    let p = Pkg::new("bad");
    std::fs::write(p.dir.join("lib/kei.spec"), "{ not json").unwrap();
    let (code, v) = p.check();
    assert_eq!(code, 1);
    assert!(messages(&v)[0].starts_with("K0604"), "{v}");
    std::fs::write(p.dir.join("lib/kei.spec"), r#"{"kei_spec_version": 2}"#).unwrap();
    let (code, v) = p.check();
    assert_eq!(code, 1);
    assert!(messages(&v)[0].contains("kei_spec_version"), "{v}");
}

#[test]
fn a_single_file_is_locked_beside_it() {
    let dir = std::env::temp_dir().join(format!("kei-speclock-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("t.kei"),
        "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result == x + 1\n{\n    return x + 1\n}\n",
    )
    .unwrap();
    let (code, _, err) = kei(&dir, &["spec-lock", "t.kei"]);
    assert_eq!(code, 0, "{err}");
    assert!(dir.join("t.spec").exists());
    std::fs::write(dir.join("t.kei"), "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result > x\n{\n    return x + 1\n}\n")
        .unwrap();
    let (code, _, err) = kei(&dir, &["verify", "t.kei"]);
    assert_eq!(code, 1);
    assert!(err.contains("error[K0604]: the contract of `inc` differs"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn review_asks_a_human_to_read_a_changed_record() {
    let p = Pkg::new("review");
    git(&p.dir, &["init", "-q"]);
    kei(&p.dir, &["spec-lock", "lib"]);
    git(&p.dir, &["add", "-A"]);
    git(&p.dir, &["commit", "-qm", "base"]);
    // contract and record changed together: both are for a human
    p.edit("    ensures exists i in 0..len(xs): xs[i] == result\n", "");
    kei(&p.dir, &["spec-lock", "lib"]);
    let (code, out, err) = kei(&p.dir, &["review", "--base", "HEAD", "--json"]);
    assert_eq!(code, 0, "{err}");
    let r: Value = serde_json::from_str(&out).unwrap();
    let kinds: Vec<&str> = r["read"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"spec_lock_changed") && kinds.contains(&"contract_changed"), "{r}");
    let item = r["read"].as_array().unwrap().iter().find(|i| i["kind"] == "spec_lock_changed").unwrap();
    assert_eq!(item["package"], "lib");
    assert!(item["diff"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().starts_with('-')), "{item}");
}

#[test]
fn agents_cannot_lock_through_mcp() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kei"))
        .arg("mcp")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run kei mcp");
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    drop(stdin);
    let line = BufReader::new(child.stdout.take().unwrap()).lines().next().unwrap().unwrap();
    child.wait().unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    let tools = v["result"]["tools"].to_string();
    assert!(tools.contains("kei_verify") && !tools.contains("lock"), "{tools}");
}

/// Lock `before` as a single file, write `after`, and check it.
fn frozen(tag: &str, before: &str, after: &str) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("kei-speclock-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.kei"), before).unwrap();
    let (code, _, err) = kei(&dir, &["spec-lock", "t.kei"]);
    assert_eq!(code, 0, "{tag}: {err}");
    std::fs::write(dir.join("t.kei"), after).unwrap();
    let (code, _, err) = kei(&dir, &["check", "t.kei"]);
    let _ = std::fs::remove_dir_all(&dir);
    (code, err)
}

fn assert_frozen(tag: &str, before: &str, from: &str, to: &str, want: &str) {
    assert!(before.contains(from), "{tag}: {from:?}");
    let (code, err) = frozen(tag, before, &before.replacen(from, to, 1));
    assert!(code == 1 && err.contains("K0604") && err.contains(want), "{tag}: {err}");
}

fn assert_free(tag: &str, before: &str, from: &str, to: &str) {
    assert!(before.contains(from), "{tag}: {from:?}");
    let (code, err) = frozen(tag, before, &before.replacen(from, to, 1));
    assert_eq!(code, 0, "{tag}: {err}");
}

#[test]
fn what_a_contract_depends_on_is_frozen_with_it() {
    let sub = "pub fn sub(x: Int, y: Int) -> Int\n    requires 0 <= x && x <= 100 && 0 <= y && y <= 100\n    ensures result == x - y\n{\n    return x - y\n}\n";
    assert_frozen("names", sub, "sub(x: Int, y: Int)", "sub(y: Int, x: Int)", "the contract of `sub` differs");
    let dbl = "pub fn first(xs: [Int]) -> Int\n    ensures result == 0\n{\n    return 0\n}\n";
    assert_frozen("inout", dbl, "first(xs: [Int])", "first(inout xs: [Int])", "the contract of `first` differs");
    // a private refinement type in a public signature, and the private spec
    // fn its predicate calls
    let small = "spec fn ok(v: Int) -> Bool {\n    return 0 <= v && v < 10\n}\n\ntype Small = Int where ok(self)\n\npub fn twice(x: Small) -> Int\n    ensures result == 2 * x\n{\n    return 2 * x\n}\n";
    assert_frozen("privtype", small, "type Small = Int where ok(self)", "type Small = Int where ok(self) && self > 3", "`Small` differs");
    assert_frozen("privspec", small, "return 0 <= v && v < 10", "return 0 <= v && v < 0", "`ok` differs");
    // a struct field's type, and an enum payload
    let st = "struct Inner { v: Int }\n\npub struct Outer { i: Inner }\n\npub fn get(o: Outer) -> Int\n    ensures result == o.i.v\n{\n    return o.i.v\n}\n";
    assert_frozen("field", st, "struct Inner { v: Int }", "struct Inner { v: Int, w: Int }", "`Inner` differs");
    // a property's statement, and a spec fn that only an example uses
    let prop = "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result == x + 1\n{\n    return x + 1\n}\n\nspec fn big(v: Int) -> Bool {\n    return v > 5\n}\n\nproperty grows(x: Int)\n    requires x < 100\n{\n    assert inc(x) > x\n}\n\nexample five {\n    assert big(inc(5))\n}\n";
    assert_frozen("prop", prop, "assert inc(x) > x", "assert true", "`grows` differs");
    assert_frozen("exspec", prop, "return v > 5", "return v > 0", "`big` differs");
    // text in a string literal that looks like a position
    let at = "pub fn tag(s: Str) -> Bool\n    ensures result == (s == \"user@123.com\")\n{\n    return s == \"user@123.com\"\n}\n";
    assert_frozen(
        "at",
        at,
        "ensures result == (s == \"user@123.com\")",
        "ensures result == (s == \"user.com\") || result == (s == \"user@123.com\")",
        "`tag` differs",
    );
    // a generic function, through its instance
    let gen = "pub fn pick<T>(a: T, b: T, first: Bool) -> T\n    ensures first ==> result == a\n{\n    if first {\n        return a\n    }\n    return b\n}\n\npub fn use_it() -> Int\n    ensures result == 1\n{\n    return pick(1, 2, true)\n}\n";
    assert_frozen("generic", gen, "    ensures first ==> result == a\n", "", "`pick<Int>` differs");
}

#[test]
fn implementation_changes_never_trip_the_lock() {
    // `decreases`, including one that calls a new private spec fn, and a
    // spec fn's own termination measure
    let rec = "spec fn tri(n: Int) -> Int\n    decreases if n > 0 { n } else { 0 }\n{\n    return if n <= 0 { 0 } else { n + tri(n - 1) }\n}\n\npub fn sum(n: Int) -> Int\n    requires 0 <= n && n <= 1000\n    ensures result == tri(n)\n    decreases n\n{\n    if n == 0 {\n        return 0\n    }\n    return n + sum(n - 1)\n}\n";
    let rec_m = format!("{rec}\nspec fn m(n: Int) -> Int {{\n    return n\n}}\n");
    assert_free("dec", &rec_m, "    decreases n\n{", "    decreases m(n)\n{");
    assert_free("specdec", rec, "    decreases if n > 0 { n } else { 0 }\n", "    decreases if n >= 0 { n + 1 } else { 0 }\n");
    // binders that the front end numbers for recursive payloads
    let list = "pub enum List { Nil, Cons(Int, List) }\n\nspec fn size(l: List) -> Int\n    decreases l\n{\n    return match l { Nil => 0, Cons(x, r) => 1 + size(r) }\n}\n\npub fn length(l: List) -> Int\n    requires size(l) <= 1000000\n    ensures result == size(l)\n    decreases l\n{\n    match l {\n        Nil => {\n            return 0\n        }\n        Cons(x, r) => {\n            return 1 + length(r)\n        }\n    }\n}\n";
    assert_free(
        "box",
        list,
        "spec fn size",
        "fn first(l: List) -> Int {\n    match l {\n        Nil => {\n            return 0\n        }\n        Cons(x, r) => {\n            return x\n        }\n    }\n}\n\nspec fn size",
    );
    // lambdas are named by their position
    let lam = "import \"std/arrays\"\n\npub fn neg(xs: [Int]) -> Bool\n    ensures result == (exists i in 0..len(xs): xs[i] < 0)\n{\n    return arrays.any(xs, fn(x: Int) -> Bool { return x < 0 })\n}\n";
    assert_free("lambda", lam, "pub fn neg", "// moved down a line\npub fn neg");
}

#[test]
fn the_record_cannot_be_bypassed() {
    let src = "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result == x + 1\n{\n    return x + 1\n}\n";
    let dir = std::env::temp_dir().join(format!("kei-speclock-bypass-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("lib/lib.kei"), src).unwrap();
    assert_eq!(kei(&dir, &["spec-lock", "lib"]).0, 0);
    let weak = src.replace("ensures result == x + 1", "ensures result > x");
    std::fs::write(dir.join("lib/lib.kei"), &weak).unwrap();
    // one file of the package on its own
    let (code, _, err) = kei(&dir, &["check", "lib/lib.kei"]);
    assert!(code == 1 && err.contains("part of a package whose contracts are frozen"), "{err}");
    // kei fix
    let (code, _, err) = kei(&dir, &["fix", "lib"]);
    assert!(code != 0 && err.contains("K0604"), "{err}");
    // the new hash written under the old text
    std::fs::write(dir.join("lib/lib.kei"), src).unwrap();
    let lock = std::fs::read_to_string(dir.join("lib/kei.spec")).unwrap();
    std::fs::write(dir.join("lib/lib.kei"), &weak).unwrap();
    assert_eq!(kei(&dir, &["spec-lock", "lib"]).0, 0);
    let new: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("lib/kei.spec")).unwrap()).unwrap();
    let mut old: Value = serde_json::from_str(&lock).unwrap();
    old["functions"][0]["hash"] = new["functions"][0]["hash"].clone();
    std::fs::write(dir.join("lib/kei.spec"), old.to_string()).unwrap();
    let (code, _, err) = kei(&dir, &["check", "lib"]);
    assert!(code == 1 && err.contains("the contract of `inc` differs"), "{err}");
    // a record that cannot be read
    std::fs::remove_file(dir.join("lib/kei.spec")).unwrap();
    std::fs::create_dir(dir.join("lib/kei.spec")).unwrap();
    let (code, _, err) = kei(&dir, &["check", "lib"]);
    assert!(code == 1 && err.contains("K0604"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn protocols_are_frozen() {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/twophase.kei")).unwrap();
    let inv = src.lines().find(|l| l.trim_start().starts_with("invariant ")).unwrap().to_string();
    let (code, err) = frozen("proto", &src, &src.replacen(&format!("{inv}\n"), "", 1));
    assert!(code == 1 && err.contains("K0604"), "{err}");
}

#[test]
fn second_review_holes_are_closed() {
    // an enum used only through its variants, with a refinement inside
    let en = "type Small = Int where 0 <= self && self < 10\n\nenum Bx { B(Small), E }\n\nspec fn good(x: Small) -> Bool {\n    return match B(x) { B(v) => v < 10, E => false }\n}\n\npub fn ok(x: Small) -> Bool\n    ensures result == good(x)\n{\n    return x < 10\n}\n";
    assert_frozen(
        "variant",
        en,
        "type Small = Int where 0 <= self && self < 10",
        "type Small = Int where 0 <= self && self < 1000",
        "`Small` differs",
    );
    // a user's own name that looks made up is followed and never renumbered
    let named = "spec fn lambda_1(x: Int) -> Bool {\n    return x > 0\n}\n\nspec fn lambda_2(x: Int) -> Bool {\n    return x > 1\n}\n\npub fn f(x: Int) -> Int\n    requires lambda_1(x)\n    ensures result == x\n{\n    return x\n}\n";
    assert_frozen("username", named, "requires lambda_1(x)", "requires lambda_2(x)", "`f` differs");
    assert_frozen("userdef", named, "return x > 0", "return x > -5", "`lambda_1` differs");
    // a name containing lambda_ is not exempt from being missed
    let cl = "pub fn check_lambda_body(x: Int) -> Int\n    ensures result == x\n{\n    return x\n}\n\npub fn other() -> Int\n    ensures result == 1\n{\n    return 1\n}\n";
    assert_frozen("lambdaname", cl, "pub fn check_lambda_body", "fn check_lambda_body", "`check_lambda_body` is frozen");
    // comments and spacing inside an example are layout
    let ex = "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result == x + 1\n{\n    return x + 1\n}\n\nexample one {\n    assert inc(1) == 2\n}\n";
    assert_free("excomment", ex, "    assert inc(1) == 2\n", "    assert inc( 1 )  ==  2 // the next number\n");
}

#[test]
fn a_file_frozen_on_its_own_is_not_skipped_with_its_directory() {
    let dir = std::env::temp_dir().join(format!("kei-speclock-dirfile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("d")).unwrap();
    std::fs::write(
        dir.join("d/foo.kei"),
        "pub fn inc(x: Int) -> Int\n    requires x < 100\n    ensures result == x + 1\n{\n    return x + 1\n}\n",
    )
    .unwrap();
    assert_eq!(kei(&dir, &["spec-lock", "d/foo.kei"]).0, 0);
    let (code, _, err) = kei(&dir, &["check", "d"]);
    assert!(code == 1 && err.contains("frozen on its own"), "{err}");
    let (code, _, err) = kei(&dir, &["spec-lock", "d"]);
    assert!(code == 1 && err.contains("frozen on its own"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn imported_private_definitions_are_frozen() {
    let dir = std::env::temp_dir().join(format!("kei-speclock-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(dir.join("kei.mod"), "module example.com/t\n").unwrap();
    let lib = "spec fn ok(v: Int) -> Bool {\n    return v >= 0\n}\n\npub fn g(x: Int) -> Int\n    requires 0 <= x && x < 100\n    ensures ok(result)\n{\n    return x\n}\n";
    std::fs::write(dir.join("lib/lib.kei"), lib).unwrap();
    std::fs::write(dir.join("app/app.kei"), "import \"example.com/t/lib\"\n\npub fn h(x: Int) -> Int\n    requires 0 <= x && x < 100\n    ensures result == lib.g(x)\n{\n    return lib.g(x)\n}\n").unwrap();
    let (code, _, err) = kei(&dir, &["spec-lock", "app"]);
    assert_eq!(code, 0, "{err}");
    std::fs::write(dir.join("lib/lib.kei"), lib.replace("return v >= 0", "return v >= -5")).unwrap();
    let (code, _, err) = kei(&dir, &["check", "app"]);
    assert!(code == 1 && err.contains("K0604") && err.contains("ok"), "{err}");
    // only this package's own declarations are roots
    std::fs::write(dir.join("lib/lib.kei"), lib).unwrap();
    let rec: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("app/kei.spec")).unwrap()).unwrap();
    let roots: Vec<&str> = rec["functions"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(roots, ["h"], "{rec}");
    let _ = std::fs::remove_dir_all(&dir);
}
