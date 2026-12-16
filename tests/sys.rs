//! std/path, std/time, std/fs and std/rand (roadmap S2). The pure packages
//! are compared with Go's `path` and `time` on thousands of generated inputs
//! (tests/stdref); std/fs runs against a real temporary directory.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn build_pkg(pkg: &str, name: &str) -> PathBuf {
    let bin = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_kei"))
        .args(["build", pkg, "-o", bin.to_str().unwrap()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run kei");
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("fully verified"));
    bin
}

fn feed(bin: &std::path::Path, mode: &str, input: &str) -> String {
    let mut c = Command::new(bin).arg(mode).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("start");
    // write from another thread: both sides buffer, so writing everything
    // before reading would fill the pipes and deadlock
    let mut stdin = c.stdin.take().unwrap();
    let data = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&data).unwrap());
    let out = c.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

/// A small deterministic generator, so failures reproduce.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn compare(kei: &str, go: &str, input: &str, what: &str) {
    let (k, g): (Vec<&str>, Vec<&str>) = (kei.lines().collect(), go.lines().collect());
    let ins: Vec<&str> = input.lines().collect();
    assert_eq!(k.len(), g.len(), "{what}: line counts differ");
    let bad: Vec<String> =
        (0..k.len()).filter(|&i| k[i] != g[i]).take(10).map(|i| format!("{:?}: kei {:?} go {:?}", ins[i], k[i], g[i])).collect();
    assert!(bad.is_empty(), "{what}: {} of {} differ, e.g.\n{}", (0..k.len()).filter(|&i| k[i] != g[i]).count(), k.len(), bad.join("\n"));
}

#[test]
fn path_and_time_match_go() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let go_bin = std::env::temp_dir().join(format!("kei-goref-{}", std::process::id()));
    let out = Command::new("go")
        .args(["build", "-o", go_bin.to_str().unwrap(), "."])
        .current_dir(root.join("tests/stdref/goref"))
        .output()
        .expect("go is needed for this test (Go's path and time are the reference)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let kei = build_pkg("tests/stdref/kei", "kei-stdref");

    // paths: Go's own table, then every short path over a small alphabet
    // (empty and repeated slashes, dots, `..`) and longer random ones
    let mut paths: Vec<String> = [
        "",
        "abc",
        "abc/def",
        ".",
        "..",
        "../..",
        "../../abc",
        "/abc",
        "/",
        "abc/",
        "./",
        "../",
        "/abc/",
        "abc//def//ghi",
        "//abc",
        "abc/./def",
        "/./abc/def",
        "abc/.",
        "abc/def/ghi/../jkl",
        "abc/def/../..",
        "/abc/def/../../..",
        "abc/def/../../../ghi/jkl/../../../mno",
        "abc/./../def",
        "abc/../../././../def",
        "a.b/c",
        "a/b.tar.gz",
        ".hidden",
        "a/.b.",
        "...",
        "a/.../b",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let alphabet = ["a", "b", ".", "/"];
    for n in 0..=6u32 {
        for code in 0..4u64.pow(n) {
            let mut s = String::new();
            let mut c = code;
            for _ in 0..n {
                s.push_str(alphabet[(c % 4) as usize]);
                c /= 4;
            }
            paths.push(s);
        }
    }
    let mut r = Lcg(1);
    let parts = ["a", "bc", ".", "..", "", "x.y", "...", ".d"];
    for _ in 0..3000 {
        let mut s = if r.below(2) == 0 { String::from("/") } else { String::new() };
        for i in 0..r.below(8) {
            if i > 0 {
                s.push_str(if r.below(4) == 0 { "//" } else { "/" });
            }
            s.push_str(parts[r.below(parts.len() as u64) as usize]);
        }
        if r.below(4) == 0 {
            s.push('/');
        }
        paths.push(s);
    }
    let input = paths.join("\n") + "\n";
    compare(&feed(&kei, "path", &input), &feed(&go_bin, "path", &input), &input, "path");

    // times: the ends of the range, leap days, and random seconds in it
    let mut times: Vec<i64> =
        vec![0, -1, 1, 86399, 86400, -86400, -62135596800, 253402300799, 951782400, 951868800, 4107542400, 1735689599];
    for _ in 0..20000 {
        let t = (r.next() << 31 | r.next()) as i64 % (253402300799 + 62135596800 + 1) - 62135596800;
        times.push(t);
    }
    let input: String = times.iter().map(|t| format!("{t}\n")).collect();
    compare(&feed(&kei, "time", &input), &feed(&go_bin, "time", &input), &input, "time");

    // RFC 3339 texts that both accept: random times, offsets and fractions
    let mut texts = Vec::new();
    for _ in 0..5000 {
        let y = 1 + r.below(9999);
        let mo = 1 + r.below(12);
        let d = 1 + r.below(28);
        let mut s = format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}", r.below(24), r.below(60), r.below(60));
        if r.below(3) == 0 {
            s.push_str(&format!(".{}", r.below(1000000)));
        }
        match r.below(3) {
            0 => s.push('Z'),
            1 => s.push_str(&format!("+{:02}:{:02}", r.below(24), r.below(60))),
            _ => s.push_str(&format!("-{:02}:{:02}", r.below(24), r.below(60))),
        }
        texts.push(s);
    }
    let input = texts.join("\n") + "\n";
    compare(&feed(&kei, "parse", &input), &feed(&go_bin, "parse", &input), &input, "parse");

    // texts std/time rejects on purpose
    let bad = [
        "2026-12-13t15:04:05Z",
        "2026-12-13T15:04:05z",
        "2026-12-13T15:04:05",
        "2026-12-13 15:04:05Z",
        "2025-02-29T00:00:00Z",
        "2026-12-13T23:59:60Z",
        "2026-13-01T00:00:00Z",
        "0000-01-01T00:00:00Z",
        "2026-12-13T15:04:05.Z",
        "2026-12-13T15:04:05+0900",
        "2026-12-13T15:04:05+09:00x",
        "2026-1-13T15:04:05Z",
        "",
    ];
    let input = bad.join("\n") + "\n";
    let got = feed(&kei, "parse", &input);
    assert!(got.lines().all(|l| l == "error"), "{got}");
    let _ = std::fs::remove_file(&go_bin);
    let _ = std::fs::remove_file(&kei);
}

#[test]
fn fs_operations_report_errors_as_values() {
    let bin = build_pkg("tests/fs", "kei-fs");
    let dir = std::env::temp_dir().join(format!("kei-fs-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(&bin).arg(dir.to_str().unwrap()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let want = "ok /a/b/c\nok /a/b/c\nerr mkdir Exists\nok 5\nok 7\nok hello, world\nfile 12\ndir\ntrue false true\nok c/\n\
                err remove NotEmpty\nerr mkdir Exists\nok /a/g.txt\nok hello, world\nerr read NotFound\nerr read Invalid\nerr write Invalid\n\
                err list NotDir\nok /a/g.txt\nerr remove NotFound\nok /a/b/c\n";
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
    assert!(dir.join("a/b").is_dir() && !dir.join("a/b/c").exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn run_io_exchanges_input_and_output_with_a_program() {
    let bin = build_pkg("tests/proc", "kei-proc");
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let want = "cat 0 hello\nbig 0 true\nstatus 3 4\nunread 0 done\nempty 0 end\nmissing 127 \nnone -1 \n";
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn a_child_program_answers_exchange_by_exchange() {
    let bin = build_pkg("tests/child", "kei-child");
    let mut c = Command::new(&bin).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"one\ntwo\n\nlast").unwrap();
    let out = c.wait_with_output().unwrap();
    assert!(out.status.success());
    let want = "first answer [a\n]\nkept answer [b\n]\nnext answer [c\n]\nbig true\nstop 0\n\
                early ended [got hi\n]\nafter ended []\nstop 4\nmissing ended []\nstop 127\n\
                none -1\nnone ended []\nstop -1\nline one\nline two\nline \nline last\nend of input\n";
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn rand_draws_are_in_range_and_uniform() {
    let bin = build_pkg("tests/rand/props.kei", "kei-rand");
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "uniform true\npermutation true\nbytes 33\nbig true\n");
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn du_example_walks_a_tree() {
    let bin = build_pkg("examples/du", "kei-du");
    let dir = std::env::temp_dir().join(format!("kei-du-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a/b")).unwrap();
    std::fs::write(dir.join("a/x"), "abc").unwrap();
    std::fs::write(dir.join("a/b/y"), "hello").unwrap();
    let out = Command::new(&bin).arg(dir.to_str().unwrap()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    let d = dir.to_str().unwrap();
    assert_eq!(rows.len(), 3, "{text}");
    assert_eq!((rows[0][0], rows[0][1], rows[0][3]), ("5", "1", format!("{d}/a/b").as_str()));
    assert_eq!((rows[1][0], rows[1][1], rows[1][3]), ("8", "2", format!("{d}/a").as_str()));
    assert_eq!((rows[2][0], rows[2][1], rows[2][3]), ("8", "2", d));
    assert!(rows[0][2].ends_with('Z') && rows[0][2].len() == 20, "{text}");
    let o = Command::new(&bin).arg("/definitely/missing").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&bin);
}
