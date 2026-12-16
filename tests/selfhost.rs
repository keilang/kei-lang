//! The self-hosted compiler pieces in compiler/ must agree with the Rust
//! implementation. Requires z3 and a C compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

fn kei(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run kei")
}

/// Test programs for language features added after the Rust front end was
/// frozen (ADR 0001): only the Kei front end accepts them, so they are not
/// compared with the Rust parser, loader or code generator.
const POST_STAGE0: &[&str] = &[
    "tests/arrays",
    "tests/float",
    "tests/harness",
    "tests/modular",
    "tests/sound_opaque",
    "tests/example",
    "tests/counterexample",
    "examples/bank.kei",
    "tests/protocol",
    "examples/twophase.kei",
    "docs/spec/patterns",
    "docs/by-example",
    "tests/generics",
    "tests/ord",
    "tests/closures",
    "tests/scope",
    "tests/chan",
    "tests/tasknet",
    "tests/httptask",
    "tests/lighttask",
    "tests/sim",
    "tests/caps",
    "std/arrays",
    "tests/try",
    "tests/http",
    "tests/encoding",
    "tests/strings",
    "tests/fmt",
    "tests/recursive",
    "tests/speceq",
    "tests/exprs",
    "std/core",
    "std/strings",
    "std/strconv",
    "std/fmt",
    "std/json",
    "tests/json",
    "std/crypto",
    "tests/crypto",
    "tests/crypto/mlkem",
    "tests/crypto/mldsa",
    "tests/crypto/acvp",
    "tests/secret",
    "std/tls",
    "std/x509",
    "std/path",
    "std/fs",
    "std/time",
    "std/rand",
    "tests/stdref",
    "tests/fs",
    "tests/proc",
    "tests/rand",
    "tests/tls",
    "tests/x509",
    "std/strmap",
    "std/intmap",
    "std/hashmap",
    "tests/hashmap",
    "tests/hash",
    "tests/show",
    "tests/review",
    "tests/maps",
    "tests/fixed",
    "std/encoding",
    "std/net",
    "std/http",
    "examples/webserver",
    "examples/todo",
    "examples/du",
    "bench/maps.kei",
    "bench/hashmap.kei",
    "bench/ai",
];

fn kei_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if POST_STAGE0.iter().any(|d| p.ends_with(d)) {
            continue;
        }
        if p.is_dir() && name != "target" && name != "out" && !name.starts_with('.') {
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

#[test]
fn kei_parser_is_verified_and_matches_the_rust_parser() {
    let o = kei(&["verify", "compiler/parse"]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let bin = std::env::temp_dir().join(format!("keiparse-{}", std::process::id()));
    let o = kei(&["build", "compiler/keiparse", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    // syntax errors and desugaring corner cases
    let dir = std::env::temp_dir().join(format!("keiparse-cases-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        "fn f() { a.b[g(1)].c[2] = 3 }",
        "fn f() { xs[i + 1] = 2\n p.q.r = 1 }",
        "fn f() { (x) = 1 }",
        "fn f() { f(x).a = 1 }",
        "fn f() { a < b < c }",
        "fn f() -> Int { return -9223372036854775808 }",
        "fn f() -> Int { return 9223372036854775808 }",
        "import os \"a/b-c\"\nimport \"x/y-z\"\nfn f() { os.X { a: 1 } }",
        "fn f() { g(&x, 1) }",
        "pub",
        "fn f() {} import \"a\"",
        "spec x",
        "fn f() { match x { A(a, b) => { return } _ => {} } }",
        "fn f(",
    ];
    for (i, c) in cases.iter().enumerate() {
        let f = dir.join(format!("case{i}.kei"));
        std::fs::write(&f, c).unwrap();
        files.push(f);
    }
    for f in &files {
        let want = kei(&["ast", f.to_str().unwrap()]);
        let got = Command::new(&bin).arg(f).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&want.stdout), String::from_utf8_lossy(&got.stdout), "ASTs differ for {}", f.display());
        assert_eq!(want.status.code(), got.status.code(), "{}", f.display());
    }
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir_all(&dir);
}

/// compiler/stdlib embeds the standard library sources for the self-hosted
/// loader, as src/modsys.rs does for the Rust one. `KEI_REGEN=1` rewrites it.
#[test]
fn embedded_stdlib_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pkgs = [
        ("std/core", "core.kei"),
        ("std/math", "math.kei"),
        ("std/arrays", "arrays.kei"),
        ("std/os", "os.kei"),
        ("std/net", "net.kei"),
        ("std/http", "http.kei"),
        ("std/encoding", "encoding.kei"),
        ("std/strings", "strings.kei"),
        ("std/strconv", "strconv.kei"),
        ("std/fmt", "fmt.kei"),
        ("std/strmap", "strmap.kei"),
        ("std/intmap", "intmap.kei"),
        ("std/hashmap", "hashmap.kei"),
        ("std/json", "json.kei"),
        ("std/crypto", "crypto.kei"),
        ("std/tls", "tls.kei"),
        ("std/x509", "x509.kei"),
        ("std/path", "path.kei"),
        ("std/fs", "fs.kei"),
        ("std/time", "time.kei"),
        ("std/rand", "rand.kei"),
    ];
    let lit = |text: &str| {
        let mut o = String::from("\"");
        for c in text.chars() {
            match c {
                '\\' => o.push_str("\\\\"),
                '"' => o.push_str("\\\""),
                '\n' => o.push_str("\\n"),
                '\t' => o.push_str("\\t"),
                '\r' => o.push_str("\\r"),
                c => o.push(c),
            }
        }
        o.push('"');
        o
    };
    let mut want = String::from(
        "// Package stdlib: the standard library sources, embedded in the compiler.\n\
         // Generated from std/ by `KEI_REGEN=1 cargo test --test selfhost`; do not edit.\n\n\
         // Standard packages, in the order the compiler lists them.\n\
         pub fn packages() -> [Str] {\n    return [",
    );
    want.push_str(&pkgs.iter().map(|p| format!("\"{}\"", p.0)).collect::<Vec<_>>().join(", "));
    want.push_str("]\n}\n\n// The file name of a standard package, or \"\" if there is none.\npub fn file_name(pkg: Str) -> Str {\n");
    for (p, f) in &pkgs {
        want.push_str(&format!("    if pkg == \"{p}\" {{\n        return \"{f}\"\n    }}\n"));
    }
    want.push_str("    return \"\"\n}\n\n// The source of a standard package.\npub fn source(pkg: Str) -> Str {\n");
    for (p, f) in &pkgs {
        let text = std::fs::read_to_string(root.join(p).join(f)).unwrap();
        want.push_str(&format!("    if pkg == \"{p}\" {{\n        return {}\n    }}\n", lit(&text)));
    }
    want.push_str("    return \"\"\n}\n");
    let path = root.join("compiler/stdlib/stdlib.kei");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(got == want, "compiler/stdlib/stdlib.kei is stale; run `KEI_REGEN=1 cargo test --test selfhost`");
    let o = kei(&["verify", "compiler/stdlib"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn embedded_runtime_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(root.join("src/codegen.rs")).unwrap();
    let extract = |name: &str| {
        let marker = format!("const {name}: &str = r#\"");
        let start = src.find(&marker).unwrap() + marker.len();
        let end = start + src[start..].find("\"#;").unwrap();
        &src[start..end]
    };
    let mut want = String::from(
        "// Package genrt: the C runtime that generated programs start with.\n\
         // Generated from src/codegen.rs by `KEI_REGEN=1 cargo test --test selfhost`; do not edit.\n\n\
         pub fn runtime() -> Str {\n    return ",
    );
    want.push_str(&lit(extract("RUNTIME")));
    want.push_str("\n}\n\npub fn runtime_os() -> Str {\n    return ");
    want.push_str(&lit(extract("RUNTIME_OS")));
    want.push_str("\n}\n\npub fn runtime_net() -> Str {\n    return ");
    want.push_str(&lit(extract("RUNTIME_NET")));
    want.push_str("\n}\n\npub fn harness_prelude() -> Str {\n    return ");
    want.push_str(&lit(extract("HARNESS_PRELUDE")));
    want.push_str("\n}\n\npub fn harness_scalars() -> Str {\n    return ");
    want.push_str(&lit(extract("HARNESS_SCALARS")));
    want.push_str("\n}\n\npub fn runtime_threads() -> Str {\n    return ");
    let file = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
    want.push_str(&lit(&file("runtime/threads.c")));
    want.push_str("\n}\n\npub fn runtime_crypto() -> Str {\n    return ");
    want.push_str(&lit(&(file("runtime/hacl/hacl.c") + &file("runtime/crypto.c"))));
    want.push_str("\n}\n\npub fn runtime_mlkem() -> Str {\n    return ");
    want.push_str(&lit(&(file("runtime/libcrux/mlkem.c") + &file("runtime/crypto_mlkem.c"))));
    want.push_str("\n}\n\npub fn runtime_mldsa() -> Str {\n    return ");
    want.push_str(&lit(&(file("runtime/mldsa/mldsa.c") + &file("runtime/crypto_mldsa.c"))));
    want.push_str("\n}\n");
    let path = root.join("compiler/genrt/genrt.kei");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(got == want, "compiler/genrt/genrt.kei is stale; run `KEI_REGEN=1 cargo test --test selfhost`");
}

/// compiler/seed/keifront.c is the C that keifront makes of its own
/// sources (roadmap R6c): `kei` builds the front end from it, so no other
/// compiler is needed. `KEI_REGEN=1` rewrites it (after a change to the
/// generated stdlib or genrt, build again and run it once more: the seed is
/// made from the sources embedded in `kei`).
#[test]
fn keifront_seed_is_up_to_date() {
    let o = kei(&["__seed"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let want = String::from_utf8(o.stdout).unwrap();
    assert!(want.starts_with("/* keifront, compiled by itself") && want.contains("int main("), "{}", &want[..want.len().min(500)]);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("compiler/seed/keifront.c");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(got == want, "compiler/seed/keifront.c is stale; run `KEI_REGEN=1 cargo test --test selfhost`");
}

fn lit(text: &str) -> String {
    let mut o = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

#[test]
fn kei_loader_is_verified_and_matches_the_rust_loader() {
    let o = kei(&["verify", "compiler/load"]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let bin = std::env::temp_dir().join(format!("keiload-{}", std::process::id()));
    let o = kei(&["build", "compiler/keiload", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    // every package directory and file of the repository
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mut inputs: Vec<PathBuf> = files.iter().map(|f| f.parent().unwrap().to_path_buf()).collect();
    inputs.sort();
    inputs.dedup();
    // a directory that holds a post-stage0 file links that file too
    inputs.retain(|d| !POST_STAGE0.iter().any(|f| f.ends_with(".kei") && root.join(f).parent() == Some(d.as_path())));
    inputs.extend(files);
    // a module with qualified names, private names, cycles and missing packages
    let m = std::env::temp_dir().join(format!("keiload-mod-{}", std::process::id()));
    let w = |p: &str, s: &str| {
        let f = m.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, s).unwrap();
    };
    w("kei.mod", "module example.com/m\n\nkei 0.1\n");
    w("a/a.kei", "import \"example.com/m/b\"\npub fn fa() -> Int { return b.fb() }\n");
    w("b/b.kei", "import \"example.com/m/a\"\npub fn fb() -> Int { return a.fa() }\n");
    w("c/c.kei", "pub enum Color { Red, Green }\nfn hidden() -> Int { return 1 }\npub fn shown(c: Color) -> Bool { return c is Red }\npub struct P { x: Int }\n");
    w("e/README", "no sources\n");
    w("ok/main.kei", "import \"example.com/m/c\"\nimport m \"std/math\"\nfn main() {\n    let k = c.Red\n    let p = c.P { x: m.abs(-1) }\n    match k { c.Green => {} _ => {} }\n    assert c.shown(k)\n}\n");
    w("unused/main.kei", "import \"example.com/m/c\"\nimport \"std/math\"\nfn main() { let k = c.Red }\n");
    w("bad/bad.kei", "import \"std/nope\"\nimport x \"example.com/m/c\"\nimport x \"example.com/m/c\"\nimport \"example.com/m/zzz\"\nimport \"example.com/m/e\"\nfn main() {}\n");
    w("bad/cyc.kei", "import \"example.com/m/a\"\nfn main() { a.fa() }\n");
    w("cyc/main.kei", "import \"example.com/m/a\"\nfn main() { a.fa() }\n");
    w("priv/main.kei", "import \"example.com/m/c\"\nfn main() { let y = c.hidden() }\n");
    w("syntax/main.kei", "import \"example.com/m/c\"\nfn main() { let = 1 }\n");
    for d in ["ok", "unused", "bad", "bad/cyc.kei", "cyc", "priv", "syntax", "e"] {
        inputs.push(m.join(d));
    }
    for p in &inputs {
        let want = kei(&["ast", "--linked", p.to_str().unwrap()]);
        let got = Command::new(&bin).arg(p).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&want.stdout),
            String::from_utf8_lossy(&got.stdout),
            "linked programs differ for {}",
            p.display()
        );
        assert_eq!(want.status.code(), got.status.code(), "{}", p.display());
        if want.status.success() {
            // the `kei core` interface (ADR 0001): lossless in Rust, and the
            // Kei loader writes the same program with the same file of each
            // declaration
            let round = kei(&["core", "--roundtrip", p.to_str().unwrap()]);
            assert!(round.status.success(), "{}: {}", p.display(), String::from_utf8_lossy(&round.stdout));
            let core = Command::new(&bin).arg("--core").arg(p).output().unwrap();
            assert!(core.status.success(), "{}", p.display());
            let f = m.with_extension("core");
            std::fs::write(&f, &core.stdout).unwrap();
            let cmp = kei(&["core", "--compare", f.to_str().unwrap(), p.to_str().unwrap()]);
            assert!(cmp.status.success(), "{}: {}", p.display(), String::from_utf8_lossy(&cmp.stdout));
            let _ = std::fs::remove_file(&f);
        }
    }
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir_all(&m);
}

#[test]
fn kei_code_generator_is_verified_and_matches_the_rust_code_generator() {
    let o = kei(&["verify", "compiler/gen"]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let tmp = std::env::temp_dir().join(format!("keigen-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let bin = tmp.join("keigen");
    let o = kei(&["build", "compiler/keigen", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    // every program of the repository (files and package directories with a main)
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mains: Vec<PathBuf> =
        files.into_iter().filter(|f| std::fs::read_to_string(f).unwrap().lines().any(|l| l.starts_with("fn main"))).collect();
    let mut inputs: Vec<PathBuf> = mains.iter().map(|f| f.parent().unwrap().to_path_buf()).collect();
    inputs.sort();
    inputs.dedup();
    inputs.extend(mains.iter().cloned());
    let out = tmp.join("want");
    let mut compared = 0;
    for p in &inputs {
        // checked mode for everything; trusted mode for the small verified examples
        let trusted = p.extension().is_some() && (p.starts_with(root.join("examples")) || p.starts_with(root.join("tests/rc")));
        for mode in [false, true] {
            if mode && !trusted {
                continue;
            }
            let mut args = vec!["build", p.to_str().unwrap(), "--emit-c", "-o", out.to_str().unwrap()];
            if !mode {
                args.push("--no-verify");
            }
            if !kei(&args).status.success() {
                continue;
            }
            let want = std::fs::read_to_string(out.with_extension("c")).unwrap();
            let mut cmd = Command::new(&bin);
            if mode {
                cmd.arg("--trusted");
            }
            let got = cmd.arg(p).output().unwrap();
            assert!(got.status.success(), "{}", p.display());
            assert!(want == String::from_utf8_lossy(&got.stdout), "generated C differs for {} (trusted: {mode})", p.display());
            compared += 1;
        }
    }
    assert!(compared > 40, "{compared}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A line of the excerpt (`  20 | fn main() {`, `     | ^~`) or the
/// `fix:` note that `kei` prints under a diagnostic.
fn is_presentation_line(l: &str) -> bool {
    let t = l.trim_start();
    let digits = t.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start();
    (l.starts_with(' ') && digits.starts_with('|')) || l.starts_with("  fix: ")
}

#[test]
fn kei_type_checker_is_verified_and_matches_the_rust_type_checker() {
    let o = kei(&["verify", "compiler/check"]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let bin = std::env::temp_dir().join(format!("keicheck-{}", std::process::id()));
    let o = kei(&["build", "compiler/keicheck", "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));

    // every package directory and file of the repository, including the
    // error corpus in tests/check and tests/ui, and files that do not lex
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mut inputs: Vec<PathBuf> = files.iter().map(|f| f.parent().unwrap().to_path_buf()).collect();
    inputs.sort();
    inputs.dedup();
    inputs.extend(files);
    inputs.push(root.join("compiler/README.md"));
    let mut failing = 0;
    for p in &inputs {
        let want = kei(&["check", p.to_str().unwrap()]);
        let got = Command::new(&bin).arg(p).output().unwrap();
        // the Rust CLI adds a source excerpt and a `kei fix` suggestion
        // under each diagnostic; the Kei checker prints the bare lines
        let want_text = String::from_utf8_lossy(&want.stderr);
        let want_bare: String = want_text.lines().filter(|l| !is_presentation_line(l)).map(|l| format!("{l}\n")).collect();
        assert_eq!(want_bare, String::from_utf8_lossy(&got.stderr), "diagnostics differ for {}", p.display());
        assert_eq!(want.status.code(), got.status.code(), "{}", p.display());
        if !want.status.success() {
            failing += 1;
        }
    }
    assert!(failing >= 14, "{failing}");
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn keic_compiles_itself_to_a_fixed_point() {
    let tmp = std::env::temp_dir().join(format!("keic-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let p = |n: &str| tmp.join(n).to_str().unwrap().to_string();
    // stage 0: the Rust compiler builds keic (fully verified)
    let o = kei(&["build", "compiler/keic", "-o", &p("keic0")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));
    // stages 1 and 2: keic builds itself
    let stage = |by: &str, out: &str| {
        let o = Command::new(p(by))
            .args(["--trusted", "-o", &p(out), "compiler/keic"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    stage("keic0", "keic1");
    stage("keic1", "keic2");
    let c1 = std::fs::read(p("keic1.c")).unwrap();
    assert!(c1 == std::fs::read(p("keic2.c")).unwrap(), "keic1 and keic2 generate different C");
    // macOS signs binaries with their file name, so compare them on Linux only
    if cfg!(target_os = "linux") {
        assert!(std::fs::read(p("keic1")).unwrap() == std::fs::read(p("keic2")).unwrap(), "keic1 and keic2 differ");
    }
    let o = kei(&["build", "compiler/keic", "--emit-c", "-o", &p("rust")]);
    assert!(o.status.success());
    assert!(c1 == std::fs::read(p("rust.c")).unwrap(), "keic generates different C than the Rust compiler");
    // the self-built compiler builds programs (generic ones too) that behave like Rust-built ones
    for f in [
        "examples/hello.kei",
        "examples/strings.kei",
        "tests/rc/inout.kei",
        "tests/generics/ok.kei",
        "tests/generics/modular",
        "tests/try/ok.kei",
        "tests/recursive/bst.kei",
        "tests/recursive/shapes.kei",
        "tests/recursive/list.kei",
        "tests/exprs/ok.kei",
        "tests/maps/ints.kei",
        "tests/closures/ok.kei",
    ] {
        let o = Command::new(p("keic2")).args(["-o", &p("prog"), f]).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let o = kei(&["build", f, "--no-verify", "-o", &p("prog_rs")]);
        assert!(o.status.success());
        let a = Command::new(p("prog")).output().unwrap();
        let b = Command::new(p("prog_rs")).output().unwrap();
        assert_eq!(a.stdout, b.stdout, "{f}");
        assert_eq!(a.status.code(), b.status.code(), "{f}");
    }
    // ... and type-checks like `kei check`
    let o = Command::new(p("keic2"))
        .args(["-o", &p("bad"), "tests/ui/immutable.kei"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("error[K0203]"), "{}", String::from_utf8_lossy(&o.stderr));
    let _ = std::fs::remove_dir_all(&tmp);
}
