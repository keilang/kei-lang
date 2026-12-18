//! The compiler pieces in compiler/ are verified, build fully verified, and
//! read every Kei file of the repository; the code generator writes the same
//! C as `kei build` and keic compiles itself to a fixed point. (They were
//! compared with the Rust front end until it was removed, roadmap R6c.)
//! Requires z3 and a C compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

fn kei(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run kei")
}

fn kei_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() && name != "target" && name != "out" && !name.starts_with('.') {
            kei_files(&p, out);
        } else if name.ends_with(".kei") {
            out.push(p);
        }
    }
}

/// `kei verify DIR` succeeds and `kei build TOOL` is fully verified.
fn verified_tool(dir: &str, tool: &str, bin: &Path) {
    let o = kei(&["verify", dir]);
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let o = kei(&["build", tool, "-o", bin.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fully verified"));
}

/// Runs `bin` on `input`: it must exit by itself (0 or 1, no crash) and say
/// something; returns whether it succeeded.
fn reads(bin: &Path, args: &[&str], input: &Path) -> bool {
    let o = Command::new(bin).args(args).arg(input).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
    let code = o.status.code();
    assert!(
        code == Some(0) || code == Some(1),
        "{} on {}: {:?}\n{}",
        bin.display(),
        input.display(),
        o.status,
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!o.stdout.is_empty() || !o.stderr.is_empty(), "{} on {}: no output", bin.display(), input.display());
    code == Some(0)
}

#[test]
fn kei_lexer_is_verified_and_reads_every_file() {
    let bin = std::env::temp_dir().join(format!("keilex-{}", std::process::id()));
    verified_tool("compiler/lex", "compiler/keilex", &bin);
    let mut files = Vec::new();
    kei_files(Path::new(env!("CARGO_MANIFEST_DIR")), &mut files);
    assert!(files.len() > 200);
    let ok = files.iter().filter(|f| reads(&bin, &[], f)).count();
    assert!(ok + 5 >= files.len(), "{ok} of {}", files.len());
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn kei_parser_is_verified_and_reads_every_file() {
    let bin = std::env::temp_dir().join(format!("keiparse-{}", std::process::id()));
    verified_tool("compiler/parse", "compiler/keiparse", &bin);
    let mut files = Vec::new();
    kei_files(Path::new(env!("CARGO_MANIFEST_DIR")), &mut files);
    for f in &files {
        reads(&bin, &[], f);
    }
    // syntax errors and desugaring corner cases (true: the file parses)
    let dir = std::env::temp_dir().join(format!("keiparse-cases-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("fn f() { a.b[g(1)].c[2] = 3 }", true),
        ("fn f() { xs[i + 1] = 2\n p.q.r = 1 }", true),
        ("fn f() { (x) = 1 }", true),
        ("fn f() { f(x).a = 1 }", false),
        ("fn f() { a < b < c }", false),
        ("fn f() -> Int { return -9223372036854775808 }", true),
        ("fn f() -> Int { return 9223372036854775808 }", false),
        ("import os \"a/b-c\"\nimport \"x/y-z\"\nfn f() { os.X { a: 1 } }", true),
        ("fn f() { g(&x, 1) }", true),
        ("pub", false),
        ("fn f() {} import \"a\"", false),
        ("spec x", false),
        ("fn f() { match x { A(a, b) => { return } _ => {} } }", true),
        ("fn f(", false),
    ];
    for (i, (c, parses)) in cases.iter().enumerate() {
        let f = dir.join(format!("case{i}.kei"));
        std::fs::write(&f, c).unwrap();
        assert_eq!(reads(&bin, &[], &f), *parses, "{c}");
    }
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir_all(&dir);
}

/// compiler/specdoc embeds the model-facing reference (docs/spec) for
/// `kei spec`, as src/spec.rs does. `kei __regen` writes it (and
/// `KEI_REGEN=1`); this is the Rust reference the Kei generator must match.
#[test]
fn embedded_spec_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
    let mut names: Vec<String> = std::fs::read_dir(root.join("docs/spec/patterns"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".kei"))
        .collect();
    names.sort();
    let mut want = String::from(
        "// Package specdoc: the language reference for models and its proof\n\
         // patterns (docs/spec), embedded for `kei spec`, and the documents\n\
         // `kei mcp` serves as resources.\n\
         // Generated from docs by `kei __regen`; do not edit.\n\n",
    );
    want.push_str(&format!("pub fn language() -> Str {{\n    return {}\n}}\n\n", lit(&read("docs/spec/kei.md"))));
    want.push_str(&format!("pub fn skill() -> Str {{\n    return {}\n}}\n\n", lit(&read("docs/spec/SKILL.md"))));
    want.push_str("// The proof patterns, in order.\npub fn patterns() -> [Str] {\n    return [");
    want.push_str(&names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", "));
    want.push_str("]\n}\n\n// The source of a proof pattern.\npub fn pattern(name: Str) -> Str {\n");
    for n in &names {
        want.push_str(&format!("    if name == \"{n}\" {{\n        return {}\n    }}\n", lit(&read(&format!("docs/spec/patterns/{n}")))));
    }
    want.push_str(
        "    return \"\"\n}\n\n// A document `kei mcp` serves: agents, language, packages or concept.\npub fn doc(name: Str) -> Str {\n",
    );
    for (n, f) in [
        ("agents", "AGENTS.md"),
        ("language", "docs/03-language.md"),
        ("packages", "docs/04-packages.md"),
        ("concept", "docs/02-concept.md"),
    ] {
        want.push_str(&format!("    if name == \"{n}\" {{\n        return {}\n    }}\n", lit(&read(f))));
    }
    want.push_str("    return \"\"\n}\n");
    let path = root.join("compiler/specdoc/specdoc.kei");
    if std::env::var("KEI_REGEN").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    let got = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(got == want, "compiler/specdoc/specdoc.kei is stale; run `kei __regen`");
}

/// compiler/stdlib embeds the standard library sources for the self-hosted
/// loader, as src/modsys.rs does for `kei`. `KEI_REGEN=1` rewrites it.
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
    let mut want = String::from(
        "// Package stdlib: the standard library sources, embedded in the compiler.\n\
         // Generated from std/ by `kei __regen`; do not edit.\n\n\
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
    assert!(got == want, "compiler/stdlib/stdlib.kei is stale; run `kei __regen`");
    let o = kei(&["verify", "compiler/stdlib"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// `kei __regen` (compiler/cli/regen.kei) writes compiler/stdlib, specdoc
/// and genrt itself; it must find them as the Rust tests above build them.
#[test]
fn kei_regen_finds_the_generated_packages_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let o = Command::new(env!("CARGO_BIN_EXE_kei")).args(["__regen", "--check"]).current_dir(root).output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let o = Command::new(env!("CARGO_BIN_EXE_kei")).args(["__regen", "--bogus"]).current_dir(root).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

/// compiler/genrt embeds the C runtime (runtime/*.c), which src/codegen.rs
/// includes too.
#[test]
fn embedded_runtime_is_up_to_date() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
    let mut want = String::from(
        "// Package genrt: the C runtime that generated programs start with.\n\
         // Generated from runtime/ by `kei __regen`; do not edit.\n\n\
         pub fn runtime() -> Str {\n    return ",
    );
    want.push_str(&lit(&file("runtime/core.c")));
    want.push_str("\n}\n\npub fn runtime_os() -> Str {\n    return ");
    want.push_str(&lit(&file("runtime/os.c")));
    want.push_str("\n}\n\npub fn runtime_net() -> Str {\n    return ");
    want.push_str(&lit(&file("runtime/net.c")));
    want.push_str("\n}\n\npub fn harness_prelude() -> Str {\n    return ");
    want.push_str(&lit(&file("runtime/harness_prelude.c")));
    want.push_str("\n}\n\npub fn harness_scalars() -> Str {\n    return ");
    want.push_str(&lit(&file("runtime/harness_scalars.c")));
    want.push_str("\n}\n\npub fn runtime_threads() -> Str {\n    return ");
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
    assert!(got == want, "compiler/genrt/genrt.kei is stale; run `kei __regen`");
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
fn kei_loader_is_verified_and_links_every_package() {
    let bin = std::env::temp_dir().join(format!("keiload-{}", std::process::id()));
    verified_tool("compiler/load", "compiler/keiload", &bin);

    // every package directory and file of the repository
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mut inputs: Vec<PathBuf> = files.iter().map(|f| f.parent().unwrap().to_path_buf()).collect();
    inputs.sort();
    inputs.dedup();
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
    for p in &inputs {
        reads(&bin, &[], p);
        reads(&bin, &["--core"], p);
    }
    // (true: the package links)
    for (d, links) in [
        ("ok", true),
        ("unused", false),
        ("bad", false),
        ("bad/cyc.kei", false),
        ("cyc", false),
        ("priv", true),
        ("syntax", false),
        ("e", false),
    ] {
        assert_eq!(reads(&bin, &[], &m.join(d)), links, "{d}");
    }
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir_all(&m);
}

/// The C of `kei build` comes from compiler/gen through keifront, and
/// `tests/codegen_port.rs` compares it with src/codegen.rs; keigen (load and
/// generate, without the later front-end passes) must stay verified and
/// write C for every program.
#[test]
fn kei_code_generator_is_verified_and_writes_every_program() {
    let tmp = std::env::temp_dir().join(format!("keigen-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let bin = tmp.join("keigen");
    verified_tool("compiler/gen", "compiler/keigen", &bin);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    kei_files(root, &mut files);
    let mains: Vec<PathBuf> =
        files.into_iter().filter(|f| std::fs::read_to_string(f).unwrap().lines().any(|l| l.starts_with("fn main"))).collect();
    let mut written = 0;
    for p in &mains {
        for args in [&[][..], &["--trusted"][..]] {
            if reads(&bin, args, p) {
                written += 1;
            }
        }
    }
    assert!(written > 200, "{written}");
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
fn kei_type_checker_is_verified_and_reports_like_kei_check() {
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
        // the `kei` CLI adds a source excerpt and a `kei fix` suggestion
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
    // `kei build` builds keic (fully verified)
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
    assert!(c1 == std::fs::read(p("rust.c")).unwrap(), "keic generates different C than `kei build`");
    // the self-built compiler builds programs (generic ones too) that behave like `kei build` ones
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
