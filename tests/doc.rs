//! Roadmap D4: `kei doc` and the Kei by Example tutorial. Every `pub`
//! declaration of the standard library is documented with its contract, the
//! pages in docs/api are up to date, and every example in docs/by-example is
//! proved under `--strict` and prints what its `// Output:` comment says.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn kei(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(root()).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kei-doc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The declarations a reader of `src` should find: every top-level line
/// that starts with `pub`, with the name it declares.
fn public_names(src: &str) -> Vec<String> {
    let mut out = vec![];
    for line in src.lines().filter(|l| l.starts_with("pub ")) {
        let words: Vec<&str> = line.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
        let kw = ["pub", "fn", "spec", "opaque", "lemma", "extern", "type", "capability", "struct", "enum", "protocol", "actor"];
        let name = words.iter().find(|w| !kw.contains(w)).expect("a declared name");
        out.push(name.to_string());
    }
    out
}

#[test]
fn every_public_declaration_of_std_is_documented_with_its_contract() {
    let dir = scratch("std");
    let (code, _, err) = kei(&["doc", "std", "-o", dir.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let mut packages = 0;
    for e in std::fs::read_dir(root().join("std")).unwrap() {
        let pkg = e.unwrap().path();
        let name = pkg.file_name().unwrap().to_str().unwrap().to_string();
        let page = std::fs::read_to_string(dir.join("std").join(format!("{name}.md"))).unwrap_or_else(|_| panic!("a page for std/{name}"));
        let mut srcs = String::new();
        for f in std::fs::read_dir(&pkg).unwrap() {
            let f = f.unwrap().path();
            if f.extension().map(|x| x == "kei").unwrap_or(false) {
                srcs.push_str(&std::fs::read_to_string(f).unwrap());
            }
        }
        let names = public_names(&srcs);
        let headings: Vec<&str> = page.lines().filter_map(|l| l.strip_prefix("### `").and_then(|l| l.strip_suffix('`'))).collect();
        assert_eq!(headings.len(), names.len(), "std/{name}: one entry per pub declaration");
        for n in &names {
            assert!(headings.contains(&n.as_str()), "std/{name}: no entry for `{n}`");
        }
        // every contract line of a public function appears as written
        let lines: Vec<&str> = srcs.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if !l.starts_with("pub ") || !l.contains("fn ") || l.trim_end().ends_with('{') {
                continue;
            }
            for c in lines[i + 1..].iter().take_while(|c| c.starts_with("    ")) {
                let t = c.trim_start();
                if ["requires ", "ensures ", "decreases "].iter().any(|k| t.starts_with(k)) {
                    assert!(page.contains(c), "std/{name}: contract line missing from the page: {c}");
                }
            }
        }
        packages += 1;
    }
    assert!(packages >= 20, "{packages}");
    let index = std::fs::read_to_string(dir.join("README.md")).unwrap();
    assert!(index.contains("[`std/strings`](std/strings.md)"), "{index}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_committed_api_pages_are_up_to_date() {
    let (code, _, err) = kei(&["doc", "std", "-o", "docs/api", "--check"]);
    assert_eq!(code, 0, "run `kei doc std -o docs/api`:\n{err}");
}

#[test]
fn html_pages_escape_the_source_and_link_the_index() {
    let dir = scratch("html");
    let (code, _, err) = kei(&["doc", "std/strings", "--html", "-o", dir.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let page = std::fs::read_to_string(dir.join("std/strings.html")).unwrap();
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(page.contains("<section id=\"has_prefix\">"), "{page}");
    assert!(page.contains("len(p) &lt;= len(s) &amp;&amp;"), "contracts are escaped");
    assert!(page.contains("<code>Option&lt;Int&gt;</code>"), "backticks in comments become code");
    let index = std::fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(index.contains("href=\"std/strings.html\""), "{index}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_package_page_has_the_doc_comments_and_private_declarations_on_request() {
    let dir = scratch("pkg");
    let src = "// shapes: areas of shapes.\n//\n// Nothing here allocates.\n\nimport \"std/math\"\n\n// A shape.\npub enum Shape {\n    Square(Int),\n    Dot,\n}\n\n// The area of s.\n// Squares are side * side.\npub fn area(s: Shape) -> Int\n    requires match s { Square(n) => 0 <= n && n <= 1000, Dot => true }\n    ensures result >= 0\n{\n    let a = match s {\n        Square(n) => n * n,\n        Dot => 0,\n    }\n    return a\n}\n\npub fn twice(x: Int) -> Int\n    requires 0 <= x && x <= 1000\n{\n    let y = math.max(x, 0)\n    return y + y\n}\n\nfn helper() -> Int {\n    return 1\n}\n\npub fn named(s: Str) -> Bool\n    ensures result == (s == \"né\") {\n    let t = s == \"né\"\n    return t\n}\n";
    std::fs::write(dir.join("shapes.kei"), src).unwrap();
    let (code, out, err) = kei(&["doc", dir.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("shapes: areas of shapes.\n\nNothing here allocates."), "{out}");
    assert!(out.contains("### `Shape`\n\n```kei\npub enum Shape {\n    Square(Int),\n    Dot,\n}\n```\n\nA shape."), "{out}");
    // a function with a body shows its contract and the comment, not the body
    assert!(out.contains("```kei\npub fn area(s: Shape) -> Int\n    requires match s { Square(n) => 0 <= n && n <= 1000, Dot => true }\n    ensures result >= 0\n```\n\nThe area of s.\nSquares are side * side."), "{out}");
    assert!(out.contains("pub fn twice(x: Int) -> Int\n    requires 0 <= x && x <= 1000\n```"), "{out}");
    assert!(!out.contains("helper"), "{out}");
    // columns count characters: the cut before `{` is right after UTF-8 text
    assert!(out.contains("```kei\npub fn named(s: Str) -> Bool\n    ensures result == (s == \"né\")\n```"), "{out}");
    let (code, out, err) = kei(&["doc", "--private", dir.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    // a single-return body is part of the contract, so it is shown
    assert!(out.contains("fn helper() -> Int {\n    return 1\n}"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_parse_is_reported() {
    let dir = scratch("bad");
    std::fs::write(dir.join("bad.kei"), "pub fn f( {\n").unwrap();
    let (code, _, err) = kei(&["doc", dir.join("bad.kei").to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(err.contains("bad.kei:1:") && err.contains("K01"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn expected_output(src: &str) -> String {
    let at = src.find("\n// Output:\n").expect("an `// Output:` comment") + "\n// Output:\n".len();
    let mut out = String::new();
    for l in src[at..].lines() {
        let l = l.strip_prefix("//").expect("only comment lines after `// Output:`");
        out.push_str(l.strip_prefix(' ').unwrap_or(l));
        out.push('\n');
    }
    out
}

#[test]
fn every_kei_by_example_program_is_proved_and_prints_its_output() {
    let dir = root().join("docs/by-example");
    let mut examples: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    examples.sort();
    assert_eq!(examples.len(), 20, "{examples:?}");
    let index = std::fs::read_to_string(dir.join("README.md")).unwrap();
    std::thread::scope(|s| {
        let runs: Vec<_> = examples
            .iter()
            .map(|ex| {
                let index = &index;
                s.spawn(move || {
                    let name = ex.file_name().unwrap().to_str().unwrap().to_string();
                    assert!(index.contains(&format!("({name}/main.kei)")), "README.md lists {name}");
                    let path = format!("docs/by-example/{name}");
                    let src = std::fs::read_to_string(ex.join("main.kei")).unwrap();
                    assert!(src.starts_with("// Kei by Example: "), "{name}: title comment");
                    let (code, out, err) = kei(&["verify", "--strict", &path]);
                    assert_eq!(code, 0, "{name}:\n{out}{err}");
                    let (code, out, err) = kei(&["test", "--strict", &path]);
                    assert_eq!(code, 0, "{name}:\n{out}{err}");
                    let bin = std::env::temp_dir().join(format!("kei-by-example-{name}-{}", std::process::id()));
                    let (code, _, err) = kei(&["build", "--strict", &path, "-o", bin.to_str().unwrap()]);
                    assert_eq!(code, 0, "{name}:\n{err}");
                    let run = Command::new(&bin).output().unwrap();
                    let _ = std::fs::remove_file(&bin);
                    assert!(run.status.success(), "{name}");
                    assert_eq!(String::from_utf8_lossy(&run.stdout), expected_output(&src), "{name}: output");
                })
            })
            .collect();
        for r in runs {
            if let Err(e) = r.join() {
                std::panic::resume_unwind(e);
            }
        }
    });
}
