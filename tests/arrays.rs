//! The facts of `[T]` speak of its elements only: an empty array of a
//! refinement type is proved, and an array whose elements cannot exist, or
//! one built in a specification from values that break their type, proves
//! nothing.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn refined_arrays_speak_of_their_elements_only() {
    let (_, out, err) = kei(&["verify", "tests/arrays/refined.kei", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}{err}"));
    let fns = v["functions"].as_array().unwrap_or_else(|| panic!("{out}{err}"));
    assert!(fns.len() >= 9, "{out}");
    for f in fns {
        let name = f["name"].as_str().unwrap();
        if name.starts_with("bad") {
            assert_ne!(f["status"], "proved", "unsound proof of {name}: {out}{err}");
        } else {
            assert_eq!(f["status"], "proved", "{name}: {out}{err}");
        }
    }
}
