//! Standard packages written with generics, `Option` and `Result`. Only the
//! Kei front end accepts them, so these tests do not run in the stage0 CI job
//! (`KEI_STAGE0=1`, ADR 0001).

use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn strings_properties_hold() {
    let (code, out, err) = kei(&["test", "tests/strings/props.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
    for p in ["std/strings/strings.kei", "std/strconv/strconv.kei", "std/fmt/fmt.kei"] {
        let (code, out, err) = kei(&["verify", p]);
        assert_eq!(code, 0, "{p}: {out}{err}");
    }
}
