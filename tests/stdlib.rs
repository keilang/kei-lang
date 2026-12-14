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
    // ML-KEM-768/1024 (libcrux): the 100 NIST KAT cases and round trips
    let (code, out, err) = kei(&["test", "tests/crypto/mlkem/props.kei", "-n", "20"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
    // ML-DSA (mldsa-native): sign/verify round trips and tampering
    let (code, out, err) = kei(&["test", "tests/crypto/mldsa/props.kei", "-n", "20"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
}

/// The NIST ACVP vectors for ML-DSA (key generation, signing, verification)
/// and ML-KEM-768/1024 (key generation, encapsulation, decapsulation, the
/// encapsulation key check): every case of the interfaces std/crypto offers
/// (tests/crypto/acvp/gen.py says which).
#[test]
fn acvp_vectors_for_post_quantum_crypto() {
    let bin = std::env::temp_dir().join(format!("acvptool-{}", std::process::id()));
    let (code, out, err) = kei(&["build", "tests/crypto/acvp/tool", "-o", bin.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    for (file, n) in [("mldsa-keygen", 75), ("mldsa-sign", 90), ("mldsa-verify", 45), ("mlkem", 140)] {
        let data = std::fs::read(format!("tests/crypto/acvp/data/{file}.txt")).unwrap();
        let mut child = std::process::Command::new(&bin)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("run acvp tool");
        // write from another thread: the tool reads all of stdin before it
        // writes, but a pipe would still block on a large file
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || {
            use std::io::Write;
            stdin.write_all(&data).unwrap();
        });
        let out = child.wait_with_output().unwrap();
        writer.join().unwrap();
        let out = String::from_utf8_lossy(&out.stdout).to_string();
        assert_eq!(out, format!("passed {n} of {n}\n"), "{file}");
    }
    let _ = std::fs::remove_file(&bin);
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

/// Runs the std/x509 test tool on a PEM file with the given arguments.
fn x509_tool(bin: &std::path::Path, pem: &[u8], args: &[&str]) -> String {
    use std::io::Write;
    let mut child = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("run x509 tool");
    child.stdin.take().unwrap().write_all(pem).unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// std/x509: every function is proved; certificates made by Python's
/// `cryptography` parse and their chains check out (Ed25519, ECDSA P-256,
/// RSA PKCS#1 v1.5 and RSA-PSS signatures); malformed, tampered and
/// unknown-critical certificates are refused; and every root of the system
/// store parses, with every RSA and P-256 self-signature valid.
#[test]
fn x509_parses_and_checks_certificates() {
    let (code, out, err) = kei(&["verify", "tests/x509/proved", "--strict", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    let fns: Vec<_> = v["functions"].as_array().unwrap().iter().filter(|f| f["name"].as_str().unwrap().starts_with("std/x509.")).collect();
    assert!(fns.len() >= 25, "{out}");
    for f in fns {
        assert_eq!(f["status"], "proved", "{f}");
    }
    let (code, out, err) = kei(&["test", "tests/x509/props.kei", "-n", "200"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("all property-based tests passed") || out.contains("all property-based tests passed"), "{out}{err}");
    let bin = std::env::temp_dir().join(format!("x509tool-{}", std::process::id()));
    let (code, out, err) = kei(&["build", "tests/x509/tool", "-o", bin.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    let data = |f: &str| std::fs::read(format!("{}/tests/x509/data/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let run = |f: &str, host: &str| x509_tool(&bin, &data(f), &["chain", host]);

    let out = run("chain-ecdsa.pem", "x.example.com");
    assert!(out.starts_with("ok ecdsa ed25519 ca=0 self=0 20250101000000-20350101000000\nok rsa-pkcs1 p256 ca=1 self=0"), "{out}");
    assert!(out.contains("signed 0 1\nsigned 1 1\nhost 1\n"), "{out}");
    for (host, want) in
        [("example.com", "1"), ("EXAMPLE.com.", "1"), ("a.b.example.com", "0"), ("example.org", "0"), ("*.example.com", "0")]
    {
        assert!(run("chain-ecdsa.pem", host).ends_with(&format!("host {want}\n")), "{host}");
    }
    let out = run("chain-pss.pem", "www.kei.test");
    assert!(out.starts_with("ok rsa-pss p256 ca=0"), "{out}");
    assert!(out.contains("signed 0 1\nsigned 1 1\nhost 1\n"), "{out}");
    let out = run("chain-ed25519.pem", "a.kei.test");
    assert!(out.contains("ok ed25519 ed25519 ca=1 self=1"), "{out}");
    assert!(out.contains("signed 0 1\nhost 1\n"), "{out}");

    // A certificate checked against the wrong issuer, or with a changed byte.
    let mut wrong = data("chain-ecdsa.pem");
    let root = data("chain-pss.pem");
    let leaf_end = String::from_utf8_lossy(&wrong).find("-----END CERTIFICATE-----\n").unwrap() + 26;
    wrong.truncate(leaf_end);
    wrong.extend_from_slice(&root);
    assert!(x509_tool(&bin, &wrong, &["chain", "example.com"]).contains("signed 0 0\n"));
    assert!(run("tampered.pem", "example.com").contains("signed 0 0\n"));

    let out = run("critical-unknown.pem", "x");
    assert!(out.starts_with("err x509: unsupported critical extension"), "{out}");
    assert!(run("noncritical-unknown.pem", "x").starts_with("ok "));
    let out = run("malformed.pem", "x");
    let lines: Vec<_> = out.lines().filter(|l| l.starts_with("err ")).collect();
    assert_eq!(lines.len(), 3, "{out}");

    // Chain verification: the last certificate of each file is the root.
    let verify =
        |f: &str, host: &str, now: &str| x509_tool(&bin, &data(f), &["verify", host, now, "1"]).lines().last().unwrap_or("").to_string();
    assert_eq!(verify("chain-ecdsa.pem", "x.example.com", "20300101000000"), "verified 3");
    assert_eq!(verify("chain-pss.pem", "www.kei.test", "20300101000000"), "verified 3");
    assert_eq!(verify("chain-ed25519.pem", "a.kei.test", "20300101000000"), "verified 2");
    assert_eq!(
        verify("chain-ecdsa.pem", "x.example.com", "20360101000000"),
        "refused x509: the certificate has expired or is not yet valid"
    );
    assert_eq!(
        verify("chain-ecdsa.pem", "x.example.org", "20300101000000"),
        "refused x509: the certificate is not valid for x.example.org"
    );
    assert!(verify("pathlen.pem", "deep.kei.test", "20300101000000").starts_with("refused x509: no trusted issuer"));
    assert!(verify("non-ca-issuer.pem", "c.kei.test", "20300101000000").starts_with("refused x509: no trusted issuer"));
    assert_eq!(verify("client-only.pem", "client.kei.test", "20300101000000"), "refused x509: the certificate is not for TLS servers");
    assert!(verify("tampered.pem", "example.com", "20300101000000").starts_with("refused"));

    // The system's root store, where there is one.
    if let Ok(pem) = std::fs::read("/etc/ssl/certs/ca-certificates.crt") {
        let out = x509_tool(&bin, &pem, &[]);
        assert!(out.lines().count() >= 50, "{out}");
        for l in out.lines() {
            assert!(l.starts_with("ok "), "{l}");
            if l.starts_with("ok rsa-pkcs1 ") || l.starts_with("ok rsa-pss ") || l.starts_with("ok ecdsa p256 ") {
                assert!(l.contains(" self=1 "), "{l}");
            }
        }
    }
    let _ = std::fs::remove_file(bin);
}

/// std/arrays: the first-order helpers are proved and tested; `map`,
/// `filter`, `fold`, `any` and `all` are proved for each function passed to
/// them (tests/closures, roadmap L6).
#[test]
fn arrays_are_proved_and_tested() {
    let (code, out, err) = kei(&["cert", "std/arrays"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    for f in v["functions"].as_array().unwrap() {
        assert!(f["level"] == "proved+tested" || f["level"] == "proved", "{f}");
    }
}
