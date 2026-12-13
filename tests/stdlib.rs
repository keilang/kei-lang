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

#[test]
fn json_properties_hold() {
    let (code, out, err) = kei(&["verify", "std/json", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["test", "tests/json/props.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}

/// JSONTestSuite (tests/json/JSONTestSuite): every `y_` file is accepted and
/// round-trips, every `n_` file is rejected. Deliberate choices: duplicate
/// keys are rejected (as in Go's encoding/json/v2), and of the
/// implementation-defined `i_` files only the large numbers (kept as text)
/// and 500 nested arrays are accepted; invalid UTF-8, lone surrogates, BOMs
/// and UTF-16 input are rejected.
#[test]
fn json_test_suite() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let bin = std::env::temp_dir().join(format!("kei-jsoncheck-{}", std::process::id()));
    let (code, _, err) = kei(&["build", "tests/json/check", "-o", bin.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let dir = root.join("tests/json/JSONTestSuite/test_parsing");
    let mut files: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files.len(), 318);
    let mut args = vec!["--roundtrip".to_string()];
    args.extend(files.iter().cloned());
    let out = Command::new(&bin).args(&args).output().unwrap();
    let _ = std::fs::remove_file(&bin);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), files.len(), "{text}");
    for (line, path) in lines.iter().zip(&files) {
        let name = path.rsplit('/').next().unwrap();
        let accepted = line.starts_with("accept ");
        let want = match &name[..2] {
            "y_" => !name.starts_with("y_object_duplicated_key"),
            "n_" => false,
            _ => name.starts_with("i_number_") || name == "i_structure_500_nested_arrays.json",
        };
        assert_eq!(accepted, want, "{line}");
        if accepted {
            assert!(line.ends_with(" same"), "{line}");
        }
    }
}

/// std/crypto: every function is proved (through a program that imports it),
/// and the HACL* primitives plus the Kei HMAC/HKDF match the FIPS/RFC
/// known-answer vectors and the round-trip properties.
#[test]
fn crypto_vectors_and_properties_hold() {
    let (code, out, err) = kei(&["verify", "tests/crypto/proved", "--strict", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    let fns: Vec<_> =
        v["functions"].as_array().unwrap().iter().filter(|f| f["name"].as_str().unwrap().starts_with("std/crypto.")).collect();
    assert!(fns.len() >= 19, "{out}");
    for f in fns {
        assert_eq!(f["status"], "proved", "{f}");
    }
    let (code, out, err) = kei(&["test", "tests/crypto/props.kei", "-n", "100"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}

/// examples/todo: the server and its API package are fully proved, and the
/// API's properties hold.
#[test]
fn todo_example_is_verified_and_tested() {
    let (code, out, err) = kei(&["verify", "examples/todo", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    assert_eq!(v["ok"], true);
    for f in v["functions"].as_array().unwrap() {
        assert_eq!(f["status"], "proved", "{f}");
    }
    let (code, out, err) = kei(&["test", "examples/todo/props/props.kei", "-n", "200"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}

/// std/tls: every function is proved, and the key schedule and record
/// protection match the ACVP / draft vectors and the round-trip properties.
#[test]
fn tls_vectors_and_properties_hold() {
    let (code, out, err) = kei(&["verify", "tests/tls/proved", "--strict", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    let fns: Vec<_> = v["functions"].as_array().unwrap().iter().filter(|f| f["name"].as_str().unwrap().starts_with("std/tls.")).collect();
    assert!(fns.len() >= 20, "{out}");
    for f in fns {
        assert_eq!(f["status"], "proved", "{f}");
    }
    let (code, out, err) = kei(&["test", "tests/tls/props.kei", "-n", "100"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}
