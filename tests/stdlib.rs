//! Standard packages written with generics, `Option` and `Result`. Only the
//! Kei front end accepts them, so these tests do not run in the stage0 CI job
//! (`KEI_STAGE0=1`, ADR 0001).

use std::process::Command;

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("bad json ({e}): {s}"))
}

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

#[test]
fn http_parser_properties_hold() {
    let (code, out, err) = kei(&["test", "tests/http/props.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}

#[test]
fn encoding_properties_hold() {
    let (code, out, err) = kei(&["test", "tests/encoding/props.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
    let (code, out, err) = kei(&["verify", "std/encoding/encoding.kei"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn webserver_example_is_fully_verified() {
    let (code, out, err) = kei(&["verify", "examples/webserver", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    assert_eq!(v["ok"], true);
    for f in v["functions"].as_array().unwrap() {
        assert_eq!(f["status"], "proved", "{f}");
    }
}
