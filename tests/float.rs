//! Roadmap L5c: `F64`, finite IEEE 754 binary64 values (ADR 0033).
//!
//! The same arithmetic is computed three ways and must agree bit for bit:
//! Rust's `f64` (the reference), the compiled Kei program (C), and the
//! verifier (Z3's floating-point theory), which has to prove each result.

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A Kei literal that reads back as v.
fn lit(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains('.') {
        return s;
    }
    match s.find('e') {
        Some(i) => format!("{}.0{}", &s[..i], &s[i..]),
        None => format!("{s}.0"),
    }
}

/// Finite test values: the edges of the format, small fractions, and
/// random bit patterns (xorshift, fixed seed).
fn values(n: usize) -> Vec<f64> {
    let mut v = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.1,
        0.2,
        0.3,
        1.0 / 3.0,
        2.5,
        f64::MAX,
        -f64::MAX,
        f64::MIN_POSITIVE,
        5e-324,
        -5e-324,
        9007199254740993.0,
        1e16,
        123456789.125,
    ];
    let mut s: u64 = 0x9e3779b97f4a7c15;
    while v.len() < n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let x = if s.is_multiple_of(3) {
            f64::from_bits(s)
        } else {
            ((s >> 11) as f64 / (1u64 << 40) as f64 - 2048.0) * if s.is_multiple_of(5) { 1e-3 } else { 1.0 }
        };
        if x.is_finite() {
            v.push(x);
        }
    }
    v
}

fn ops(a: f64, b: f64) -> Vec<(&'static str, f64)> {
    let all = [("+", a + b), ("-", a - b), ("*", a * b), ("/", a / b)];
    all.into_iter().filter(|(_, r)| r.is_finite()).collect()
}

#[test]
fn arithmetic_agrees_with_ieee_754_in_c_and_in_the_verifier() {
    let vals = values(64);
    let pairs: Vec<(f64, f64)> = vals.iter().zip(vals.iter().rev()).map(|(a, b)| (*a, *b)).collect();
    // the compiled program prints each result; the asserts must be proved
    let mut src = String::from("fn main(io: Io) {\n");
    let mut asserts = String::from("fn facts() {\n");
    let mut expect = String::new();
    for (a, b) in &pairs {
        for (op, r) in ops(*a, *b) {
            let _ = writeln!(src, "    println(io, {} {op} {})", lit(*a), lit(*b));
            let _ = writeln!(asserts, "    assert {} {op} {} == {}", lit(*a), lit(*b), lit(r));
            let _ = writeln!(expect, "{}", r.to_bits());
        }
        let _ = writeln!(src, "    println(io, {} < {})", lit(*a), lit(*b));
        let _ = writeln!(expect, "{}", if a < b { "true" } else { "false" });
    }
    src.push_str("}\n");
    asserts.push_str("}\n");
    let dir = std::env::temp_dir().join(format!("kei-float-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ieee.kei");
    std::fs::write(&file, format!("{asserts}\n{src}")).unwrap();
    let (code, out, err) = kei(&["run", file.to_str().unwrap(), "--strict"]);
    assert_eq!(code, 0, "{err}");
    // every printed value reads back as the same bits as Rust's result
    let got: Vec<String> = out
        .lines()
        .map(|l| match l {
            "true" | "false" => l.to_string(),
            _ => l.parse::<f64>().unwrap_or_else(|_| panic!("not a number: {l}")).to_bits().to_string(),
        })
        .collect();
    let want: Vec<&str> = expect.lines().collect();
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert_eq!(g, w, "result {i} differs");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn contracts_on_f64_are_proved_and_run() {
    let (code, out, err) = kei(&["run", "tests/float/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, include_str!("float/ok.out"));
    let (code, out2, err) = kei(&["run", "tests/float/ok.kei", "--no-verify"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out2, out);
    let (code, _, err) = kei(&["test", "tests/float/ok.kei", "-n", "500"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn f64_never_mixes_with_int() {
    let (code, _, err) = kei(&["check", "tests/float/err1.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:17: error[K0202]: expected F64, found Int"), "{err}");
    assert!(err.contains("F64 and Int never mix"), "{err}");
    assert!(err.contains("4:13: error[K0202]: expected F64, found Int"), "{err}");
    assert!(err.contains("5:18: error[K0202]: expected F64, found Int"), "{err}");
    assert!(err.contains("6:12: error[K0202]: expected Int, found F64"), "{err}");
}

#[test]
fn results_that_are_not_finite_are_proof_obligations() {
    let (code, _, err) = kei(&["verify", "tests/float/err2.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:15: error[K0301]: in `f`: cannot prove floating-point result is finite"), "{err}");
    assert!(err.contains("4:15: error[K0301]: in `f`: cannot prove floating-point result is finite"), "{err}");
    assert!(err.contains("5:22: error[K0301]: in `f`: cannot prove `f64_sqrt` of a non-negative value"), "{err}");
    assert!(err.contains("6:23: error[K0301]: in `f`: cannot prove `f64_to_int` of a value that fits in Int"), "{err}");
    // the counterexamples are F64 values, and running them fails the same way
    assert!(err.contains("confirmed by running it"), "{err}");
}

#[test]
fn literals_that_round_to_infinity_are_rejected() {
    let dir = std::env::temp_dir().join(format!("kei-float-lit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 2^1024 - 2^970 is halfway between the largest F64 and 2^1024
    let half = "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880177904174497792";
    let below = format!("{}1.0", &half[..half.len() - 1]);
    for (lit, ok) in [
        ("1.7976931348623157e308", true),
        ("0.000_1797_6931_3486_2315_8e312", true),
        (below.as_str(), true),
        (&format!("{half}.0"), false),
        ("1.8e308", false),
        ("1.0e400", false),
        ("1.0e-400", true),
    ] {
        let f = dir.join("lit.kei");
        std::fs::write(&f, format!("fn main(io: Io) {{\n    println(io, {lit})\n}}\n")).unwrap();
        let (code, _, err) = kei(&["check", f.to_str().unwrap()]);
        assert_eq!(code == 0, ok, "{lit}: {err}");
        if !ok {
            assert!(err.contains("2:17: error[K0102]: floating-point literal does not fit in F64"), "{lit}: {err}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
