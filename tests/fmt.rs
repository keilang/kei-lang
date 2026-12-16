//! Roadmap D1: `kei fmt`, the one layout for Kei source (compiler/fmt).

use std::path::Path;
use std::process::Command;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn kei(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(root()).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn kei_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if p.is_dir() {
            if !name.starts_with('.') && name != "target" {
                kei_files(&p, out);
            }
        } else if name.ends_with(".kei") {
            out.push(p);
        }
    }
}

#[test]
fn messy_source_gets_the_one_layout() {
    let (code, out, err) = kei(&["fmt", "--stdout", "tests/fmt/messy.kei.in"]);
    assert_eq!(code, 0, "{err}");
    let want = std::fs::read_to_string(root().join("tests/fmt/messy.kei")).unwrap();
    assert_eq!(out, want);
    // formatting is idempotent
    let (code, again, err) = kei(&["fmt", "--stdout", "tests/fmt/messy.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(again, want);
}

#[test]
fn the_repository_is_formatted_and_the_layout_is_recovered() {
    // every .kei file is already in the one layout
    let (code, out, err) = kei(&["fmt", "--check", "."]);
    assert_eq!(code, 0, "{out}{err}");
    // and the formatter rebuilds it: strip all indentation and add blank
    // lines, then format; the result must be the original file
    let mut files = vec![];
    kei_files(root(), &mut files);
    assert!(files.len() > 50);
    let tmp = std::env::temp_dir().join(format!("kei-fmt-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    for (i, f) in files.iter().enumerate() {
        let src = std::fs::read_to_string(f).unwrap();
        let mangled: String = src.lines().map(|l| format!("{}\n\n\n", l.trim_start())).collect();
        let m = tmp.join(format!("{i}.kei"));
        std::fs::write(&m, &mangled).unwrap();
        let (code, out, err) = kei(&["fmt", "--stdout", m.to_str().unwrap()]);
        assert_eq!(code, 0, "{}: {err}", f.display());
        // blank lines collapse to one, so compare without them
        let squash = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n");
        assert_eq!(squash(&out), squash(&src), "{}", f.display());
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn formatting_keeps_the_syntax_tree() {
    // the syntax tree that compiler/parse prints (keiparse) for the input and the output
    let dir = std::env::temp_dir().join(format!("kei-fmt-ast-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let parse = dir.join("keiparse");
    let (code, _, err) = kei(&["build", "compiler/keiparse", "--no-verify", "-o", parse.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let ast = |f: &Path| String::from_utf8_lossy(&Command::new(&parse).arg(f).output().expect("run keiparse").stdout).into_owned();
    let src = "fn f(xs:[Int],n:Int)->Int\nrequires n>=0\n{var i=0\nwhile i<len(xs)&&xs[i]!= -n\ninvariant 0<=i&&i<=len(xs)\ndecreases len(xs)-i\n{i=i+1}\nlet p=!(i>0)||-i<n\nif p{return -i}// c\nreturn i}\n";
    let a = dir.join("a.kei");
    std::fs::write(&a, src).unwrap();
    let before = ast(&a);
    assert!(before.contains("fn"), "{before}");
    let (code, _, err) = kei(&["fmt", a.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let after = ast(&a);
    // positions move; everything else must stay
    let unpos = |s: &str| {
        s.split_whitespace()
            .map(|w| if w.starts_with('@') { w.trim_start_matches(|c: char| c == '@' || c.is_ascii_digit() || c == ':') } else { w })
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(unpos(&before), unpos(&after));
    assert!(std::fs::read_to_string(&a).unwrap().contains("    let p = !(i > 0) || -i < n\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_that_does_not_parse_is_left_alone() {
    let dir = std::env::temp_dir().join(format!("kei-fmt-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.kei");
    let src = std::fs::read_to_string(root().join("tests/fmt/bad.kei.in")).unwrap();
    std::fs::write(&bad, &src).unwrap();
    let (code, _, err) = kei(&["fmt", bad.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(err.contains("error[K0110]"), "{err}");
    assert_eq!(std::fs::read_to_string(&bad).unwrap(), src);
    let (code, out, _) = kei(&["fmt", "--check", "--json", bad.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(out.contains("\"code\":\"K0110\""), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
