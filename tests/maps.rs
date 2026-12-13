//! Roadmap L4: hash maps and sets (std/strmap, std/intmap). The packages are
//! proved for their own instances; these programs use them with other value
//! types and check the results.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn map_packages_verify() {
    for p in ["std/strmap", "std/intmap"] {
        let (code, _, err) = kei(&["verify", p, "--strict"]);
        assert_eq!(code, 0, "{p}: {err}");
    }
}

#[test]
fn word_counts_and_sets() {
    let (code, out, err) = kei(&["run", "tests/maps/words.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    // the last entry ("bird") moves into the place of the removed "cat"
    assert_eq!(out, "5\n3\ntrue\nfalse\n4\nthe\nbird\nand\ndog\ntrue\nfalse\n1\n");
    let (code, out, err) = kei(&["run", "tests/maps/ints.kei", "--strict"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "3\ntrue\nfalse\n99\n10\ntrue\n");
}

#[test]
fn a_loop_that_changes_a_map_needs_ok_in_its_invariant() {
    let (code, _, err) = kei(&["verify", "tests/maps/err1.kei"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("precondition of `std/strmap.") && err.contains("verification failed"), "{err}");
}
