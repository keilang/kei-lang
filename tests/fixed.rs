//! Roadmap L5: fixed-width integers (`Byte`, `U16`, `U32`, `I32`, ADR 0017).
//! SHA-256 written with `U32` is proved and matches the FIPS 180-4 vectors.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn sha256_is_proved_and_matches_the_test_vectors() {
    let (code, out, err) = kei(&["run", "tests/fixed/sha256.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n\
         ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n\
         248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1\n"
    );
    let (code, _, err) = kei(&["test", "tests/fixed/sha256.kei", "-n", "300"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn builtins_compute_what_the_verifier_proves() {
    let (code, out, err) = kei(&["run", "tests/fixed/ops.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "44\n67108866\n4294967280\n65534\n-2\n3\n1\n");
    // checked mode (no proofs) computes the same values
    let (code, out2, err) = kei(&["run", "tests/fixed/ops.kei", "--no-verify"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out2, out);
    let (code, _, err) = kei(&["test", "tests/fixed/ops.kei", "-n", "500"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn operands_need_one_fixed_width_type() {
    let (code, _, err) = kei(&["check", "tests/fixed/err1.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:13: error[K0202]: `wrapping_add` needs an operand of type Byte, U16, U32 or I32"), "{err}");
    assert!(err.contains("4:13: error[K0202]: `bit_xor` mixes U32 and Byte"), "{err}");
    assert!(err.contains("5:13: error[K0202]: `bit_and` works on unsigned values"), "{err}");
    assert!(err.contains("6:13: error[K0202]: `shl` needs an operand"), "{err}");
}

#[test]
fn shift_amounts_and_narrowing_are_proof_obligations() {
    let (code, _, err) = kei(&["verify", "tests/fixed/err2.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:20: error[K0301]: in `f`: cannot prove shift amount in 0..32"), "{err}");
    assert!(err.contains("4:5: error[K0301]: in `f`: cannot prove return value satisfies its type"), "{err}");
}
