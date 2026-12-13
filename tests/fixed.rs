//! Roadmap L5: fixed-width integers (`Byte`, `U16`, `U32`, `I32`, ADR 0017).
//! SHA-256 written with `U32` and SHA-512 written with `U64` (L5b, ADR 0030)
//! are proved and match the FIPS 180-4 vectors.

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
    assert!(err.contains("3:13: error[K0202]: `wrapping_add` needs an operand of type Byte, U16, U32, I32 or U64"), "{err}");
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

// Roadmap L5b: `U64` (ADR 0030).

#[test]
fn sha512_is_proved_and_matches_the_test_vectors() {
    let (code, out, err) = kei(&["run", "tests/fixed/sha512.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f\n\
         cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e\n\
         3e906ff1d14a05e3b2ade7c6e01e226c3a5bfb13ccd2424c9caff4748e83a65b9292b6ce0ab4b4804e693c84ab6e7751f751f4951d0369d1c4301bc3d96493ae\n"
    );
    let (code, _, err) = kei(&["test", "tests/fixed/sha512.kei", "-n", "50"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn u64_builtins_compute_what_the_verifier_proves() {
    let (code, out, err) = kei(&["run", "tests/fixed/u64.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "4294967295\n4294967295\n0\n0\n4294967295\n4294967295\n67108864\n2\n65535\n4294901760\n9223372036854775807\n4294967295\n6\ntrue\n"
    );
    let (code, out2, err) = kei(&["run", "tests/fixed/u64.kei", "--no-verify"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out2, out);
    let (code, _, err) = kei(&["test", "tests/fixed/u64.kei", "-n", "300"]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn u64_is_never_an_int() {
    let (code, _, err) = kei(&["check", "tests/fixed/err3.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:13: error[K0202]: expected Int, found std/core.U64"), "{err}");
    assert!(err.contains("4:18: error[K0202]: expected std/core.U64, found Int"), "{err}");
    assert!(err.contains("5:13: error[K0202]: `wrapping_add` needs U64 operands, found Int"), "{err}");
    assert!(err.contains("6:13: error[K0202]: `bit_xor` mixes U64 and U32"), "{err}");
    assert!(err.contains("7:17: error[K0202]: cannot print a value of type std/core.U64"), "{err}");
    assert!(err.contains("8:12: error[K0202]: expected Int, found std/core.U64"), "{err}");
    assert!(err.contains("convert with `u64_from`/`u64_to_int`"), "{err}");
    // a refinement of U64 sees `self` as a U64, never as a signed Int
    assert!(err.contains("11:22: error[K0202]: expected Int, found std/core.U64"), "{err}");
    assert!(err.contains("14:14: error[K0202]: cannot compare std/core.U64 with Int"), "{err}");
}

#[test]
fn u64_conversions_and_shifts_are_proof_obligations() {
    let (code, _, err) = kei(&["verify", "tests/fixed/err4.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("3:22: error[K0301]: in `f`: cannot prove `u64_from` of a non-negative Int"), "{err}");
    assert!(err.contains("4:21: error[K0301]: in `f`: cannot prove shift amount in 0..64"), "{err}");
    assert!(err.contains("5:23: error[K0301]: in `f`: cannot prove `u64_to_int` of a value below 2^63"), "{err}");
}
