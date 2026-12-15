//! End-to-end tests: run the `kei` binary on the example programs.
//! Requires `z3` and a C compiler (`zig` or `cc`) on PATH.

use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("bad json ({e}): {s}"))
}

#[test]
fn hello_runs() {
    let (code, out, _) = kei(&["run", "examples/hello.kei"]);
    assert_eq!(code, 0);
    assert_eq!(out, "hello, kei\n");
}

#[test]
fn verified_example_proves_and_runs() {
    let (code, out, err) = kei(&["verify", "examples/verified.kei", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    let v = json(&out);
    assert_eq!(v["ok"], true);
    for f in v["functions"].as_array().unwrap() {
        assert_eq!(f["status"], "proved", "{f}");
    }
    let (code, out, err) = kei(&["run", "examples/verified.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "42\n7\n9223372036854775803\n100\n300\n4950\n12\n");
}

#[test]
fn bugs_are_found_by_the_prover_with_counterexamples() {
    let (code, out, _) = kei(&["verify", "examples/bugs.kei", "--json"]);
    assert_eq!(code, 1);
    let v = json(&out);
    let diags = v["diagnostics"].as_array().unwrap();
    let find = |needle: &str| {
        diags
            .iter()
            .find(|d| d["message"].as_str().unwrap().contains(needle))
            .unwrap_or_else(|| panic!("no diagnostic containing {needle}: {out}"))
            .clone()
    };
    let abs = find("in `abs`");
    assert_eq!(abs["code"], "K0301");
    assert_eq!(abs["counterexample"][0], serde_json::json!(["x", "-9223372036854775808"]));
    let avg = find("in `average`: cannot prove division by zero");
    assert_eq!(avg["counterexample"][1], serde_json::json!(["count", "0"]));
    find("in `midpoint`: cannot prove integer overflow");
    find("in `countdown`: cannot prove loop invariant preserved");
}

#[test]
fn bugs_are_found_by_property_tests() {
    let (code, out, _) = kei(&["test", "examples/bugs.kei", "--json"]);
    assert_eq!(code, 1);
    let v = json(&out);
    let res = v["results"].as_array().unwrap();
    let get = |name: &str| res.iter().find(|r| r["fn"] == name).unwrap().clone();
    assert_eq!(get("abs")["status"], "fail");
    assert_eq!(get("abs")["input"]["x"], serde_json::json!(i64::MIN));
    assert_eq!(get("average")["status"], "fail");
    assert_eq!(get("average")["input"]["count"], 0);
    assert_eq!(get("countdown")["input"]["n"], 1);
    assert_eq!(get("midpoint")["message"], "integer overflow");
}

#[test]
fn verified_example_passes_property_tests() {
    let (code, out, err) = kei(&["test", "examples/verified.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn build_refuses_unverified_code() {
    let (code, _, err) = kei(&["build", "examples/bugs.kei", "-o", "target/bugs-should-not-exist"]);
    assert_eq!(code, 1);
    assert!(err.contains("build refused"), "{err}");
}

#[test]
fn certificate_distinguishes_proved_and_tested() {
    let (code, out, err) = kei(&["cert", "examples/tested.kei"]);
    assert_eq!(code, 0, "{err}");
    let v = json(&out);
    let lvl = |n: &str| v["functions"].as_array().unwrap().iter().find(|f| f["name"] == n).unwrap()["level"].clone();
    assert_eq!(lvl("double"), "proved+tested");
    assert_eq!(lvl("double_is_twice"), "tested");
}

fn ui(file: &str, code: &str) {
    let (status, out, _) = kei(&["check", file, "--json"]);
    assert_eq!(status, 1, "{file} should fail");
    let v = json(&out);
    let codes: Vec<String> = v["diagnostics"].as_array().unwrap().iter().map(|d| d["code"].as_str().unwrap().to_string()).collect();
    assert!(codes.iter().any(|c| c == code), "{file}: expected {code}, got {codes:?}");
}

#[test]
fn ui_errors() {
    ui("tests/ui/no_io.kei", "K0209");
    ui("tests/ui/no_decreases.kei", "K0210");
    ui("tests/ui/immutable.kei", "K0203");
    ui("tests/ui/missing_return.kei", "K0206");
    ui("tests/ui/spec_in_exec.kei", "K0207");
    ui("tests/ui/recursion_no_decreases.kei", "K0215");
    ui("tests/ui/user_extern.kei", "K0216");
    ui("tests/ui/inout_alias.kei", "K0217");
    ui("tests/ui/diverge_pure.kei", "K0218");
}

#[test]
fn search_example_proves_and_runs() {
    let (code, out, err) = kei(&["verify", "examples/search.kei"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["run", "examples/search.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "3\nmissing\n8\n[11, 9, 7, 5, 3, 1]\n[1, 3, 5, 7, 9, 11]\n");
}

#[test]
fn ledger_example_proves_tests_and_runs() {
    let (code, out, err) = kei(&["run", "examples/ledger.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "150\n150\n400\n");
    let (code, out, err) = kei(&["test", "examples/ledger.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn module_example_with_local_and_std_packages() {
    let (code, out, err) = kei(&["run", "examples/modules"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "7\n10\ntrue\n");
    let (code, out, err) = kei(&["cert", "examples/modules/geom"]);
    assert_eq!(code, 0, "{err}");
    let v = json(&out);
    for f in v["functions"].as_array().unwrap() {
        assert_eq!(f["level"], "proved+tested", "{f}");
    }
}

#[test]
fn soundness_spec_call_outside_precondition() {
    let (_, out, err) = kei(&["verify", "tests/sound/spec_call_outside_requires.kei", "--json"]);
    let v = json(&out);
    for f in v["functions"].as_array().unwrap() {
        if f["name"] == "p" || f["name"] == "q" {
            assert_ne!(f["status"], "proved", "unsound proof of {}: {out}{err}", f["name"]);
        }
    }
}

#[test]
fn soundness_nontermination_is_rejected() {
    let (code, out, err) = kei(&["verify", "tests/sound/nonterminating.kei", "--json"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("termination"), "{out}");
}

#[test]
fn recursion_example_proves_termination_and_runs() {
    let (code, out, err) = kei(&["verify", "examples/recursion.kei"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["run", "examples/recursion.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "1024\n35\ntrue\ntrue\n");
}

#[test]
fn std_library_is_proved_and_tested() {
    // std/arrays uses generics, which only the Kei front end reads: tests/stdlib.rs
    for p in ["std/math"] {
        let (code, out, err) = kei(&["cert", p]);
        assert_eq!(code, 0, "{p}: {out}{err}");
        let v = json(&out);
        for f in v["functions"].as_array().unwrap() {
            assert!(f["level"] == "proved+tested" || f["level"] == "proved", "{p}: {f}");
        }
    }
}

#[test]
fn strings_example_proves_tests_and_runs() {
    let (code, out, err) = kei(&["verify", "examples/strings.kei"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["run", "examples/strings.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "hello, kei\n6\nhello\ntrue\n42!\n");
    let (code, out, err) = kei(&["test", "examples/strings.kei", "-n", "300"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn string_bugs_have_string_counterexamples() {
    let (code, out, _) = kei(&["verify", "tests/sound/string_bounds.kei", "--json"]);
    assert_eq!(code, 1);
    assert!(out.contains("string index in bounds") && out.contains(r#"\"\""#), "{out}");
}

#[test]
fn std_os_files_args_and_exit_codes() {
    let dir = std::env::temp_dir().join(format!("kei-wc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = dir.join("wc");
    let input = dir.join("in.txt");
    std::fs::write(&input, "hello world\nfoo  bar baz\n").unwrap();
    let (code, _, err) = kei(&["build", "examples/wc", "-o", bin.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let run = |args: &[&str]| std::process::Command::new(&bin).args(args).output().unwrap();
    let o = run(&[input.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&o.stdout), format!("2 5 25 {}\n", input.display()));
    let o = run(&["/definitely/missing"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("wc: /definitely/missing: "));
    let o = run(&[]);
    assert_eq!(o.status.code(), Some(2));
    let (code, out, _) = kei(&["cert", "examples/wc"]);
    assert_eq!(code, 0);
    assert!(json(&out)["trusted_externs"].as_array().unwrap().iter().any(|x| x["name"] == "std/os.read_file"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reference counting frees every buffer: run programs with an allocation
/// counter compiled into the runtime and expect zero live buffers at exit.
#[test]
fn reference_counting_frees_everything() {
    for (file, mode) in [
        ("tests/rc/stress.kei", ""),
        ("tests/rc/stress.kei", "--no-verify"),
        ("tests/rc/push.kei", ""),
        ("tests/rc/push.kei", "--no-verify"),
        ("tests/rc/inout.kei", ""),
        ("tests/rc/inout.kei", "--no-verify"),
        ("tests/rc/shared_push.kei", ""),
        ("tests/rc/append_chain.kei", ""),
        ("tests/rc/append_chain.kei", "--no-verify"),
        ("examples/strings.kei", ""),
        ("examples/ledger.kei", ""),
        ("examples/search.kei", ""),
    ] {
        let mut args = vec!["run", file];
        if !mode.is_empty() {
            args.push(mode);
        }
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(&args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("KEI_CC", "cc -DKEI_TRACK_ALLOC")
            .output()
            .expect("run kei");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{file} {mode}: {err}");
        assert!(err.contains("kei-alloc: live=0"), "{file} {mode}: leaked buffers: {err}");
    }
}

#[test]
fn push_and_append_are_verified_and_correct() {
    let (code, out, err) = kei(&["verify", "tests/rc/push.kei"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["run", "tests/rc/push.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "[0, 1, 4, 9, 16, 25, 36, 49, 64, 81]\n10\n11\n20001\n19998\na, b, c\n100000\nabab\n");
    // pushes onto shared buffers copy without inflating the capacity
    let (code, out, err) = kei(&["run", "tests/rc/shared_push.kei"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "800\n");
    // `s = s + a + b` appends in place; operands that mention s see its old value
    for mode in ["", "--no-verify"] {
        let mut args = vec!["run", "tests/rc/append_chain.kei"];
        if !mode.is_empty() {
            args.push(mode);
        }
        let (code, out, err) = kei(&args);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "60001\n80000\nab-<2>\nq-<1>1\nkei!kei\n");
    }
}

#[test]
fn inout_parameters_are_verified_and_write_back() {
    let (code, out, err) = kei(&["verify", "tests/rc/inout.kei"]);
    assert_eq!(code, 0, "{out}{err}");
    for mode in ["", "--no-verify"] {
        let mut args = vec!["run", "tests/rc/inout.kei"];
        if !mode.is_empty() {
            args.push(mode);
        }
        let (code, out, err) = kei(&args);
        assert_eq!(code, 0, "{mode}: {err}");
        assert_eq!(out, "30\n[3, 3, 3, 3, 3, 3, 3, 3, 3, 3]\n21\n7\n[5, 6]\n", "{mode}");
    }
    // the caller's variable really changes, also inside loops
    for f in ["tests/sound/inout_changes_caller.kei", "tests/sound/inout_loop_havoc.kei"] {
        let (code, out, err) = kei(&["verify", f]);
        assert_eq!(code, 1, "unsound proof of {f}: {out}{err}");
        assert!(err.contains("cannot prove assertion"), "{f}: {err}");
    }
}

#[test]
fn soundness_sibling_matches_bind_anew() {
    let f = "tests/sound/sibling_match_binding.kei";
    let (code, out, err) = kei(&["verify", f]);
    assert_eq!(code, 1, "unsound proof of {f}: {out}{err}");
    assert!(err.contains("cannot prove assertion"), "{f}: {err}");
}

#[test]
fn soundness_if_merge_guards_refinement_types() {
    for (f, needle) in [
        ("tests/sound/if_merge_dead_refinement.kei", "cannot prove postcondition"),
        ("tests/sound/if_merge_empty_refinement_assert.kei", "cannot prove assertion"),
        ("tests/sound/if_merge_empty_refinement_ensures.kei", "cannot prove postcondition"),
        ("tests/sound_opaque/opaque_int_merge_leak.kei", "cannot prove postcondition"),
        ("tests/sound_opaque/opaque_f64_merge_leak.kei", "cannot prove postcondition"),
        ("tests/sound_opaque/opaque_loop_merge_leak.kei", "cannot prove postcondition"),
    ] {
        let (code, out, err) = kei(&["verify", f, "--json", "--no-replay", "--no-suggest"]);
        assert_eq!(code, 1, "unsound proof of {f}: {out}{err}");
        let v = json(&out);
        let bad = v["functions"].as_array().unwrap().iter().find(|x| x["name"] == "bad").expect("bad reported");
        assert_eq!(bad["status"], "failed", "{f}: {out}");
        assert!(out.contains(needle), "{f}: expected {needle} in {out}");
    }
}

#[test]
fn missing_solver_never_counts_as_proved() {
    // Without z3 nothing is proved: `kei build` must refuse instead of
    // erasing the runtime checks, and `kei verify` must report the function
    // as unknown (K0303), not proved.
    let dir = std::env::temp_dir().join(format!("kei-nosolver-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("sum.kei");
    std::fs::write(&src, "fn sum(a: Int, b: Int) -> Int {\n    return a + b\n}\n\nfn main(io: Io) {\n    println(io, sum(1, 2))\n}\n")
        .unwrap();
    let exe = dir.join("sum");
    let run =
        |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_kei")).args(args).env("KEI_Z3", "/nonexistent/z3").output().expect("run kei");
    let out = run(&["build", src.to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_ne!(out.status.code(), Some(0), "build must fail without a solver: {err}");
    assert!(err.contains("K0303"), "{err}");
    assert!(!exe.exists(), "no binary may be written");
    let out = run(&["verify", src.to_str().unwrap(), "--json"]);
    assert_ne!(out.status.code(), Some(0));
    let v = json(&String::from_utf8_lossy(&out.stdout));
    let sum = v["functions"].as_array().unwrap().iter().find(|f| f["name"] == "sum").expect("sum is reported");
    assert_eq!(sum["status"], "unknown");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_names_do_not_collide_with_runtime_helpers() {
    // `add`, `neg` and `old_x` used to clash with the C helpers `k_add`, `k_neg`
    // and the `old(x)` snapshot `k_old_x`. Both build modes must compile and run.
    for extra in [&[][..], &["--no-verify"][..]] {
        let exe = format!("target/runtime-names{}", extra.len());
        let mut args = vec!["build", "tests/names/runtime_names.kei", "-o", exe.as_str()];
        args.extend_from_slice(extra);
        let (code, _, err) = kei(&args);
        assert_eq!(code, 0, "{err}");
        let out = Command::new(&exe).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "-4");
    }
}

#[test]
fn slow_property_test_times_out_instead_of_hanging() {
    let t = std::time::Instant::now();
    let (code, out, err) = kei(&["test", "tests/pbt/slow.kei", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json(&out);
    let res = v["results"].as_array().unwrap();
    let st = |n: &str| res.iter().find(|r| r["fn"] == n).map(|r| r["status"].as_str().unwrap_or("").to_string());
    assert_eq!(st("spin").as_deref(), Some("timeout"), "{out}");
    assert_eq!(st("after").as_deref(), Some("pass"), "{out}");
    assert!(t.elapsed().as_secs() < 60, "took {:?}", t.elapsed());
}

// ADR 0012: binaries target a portable CPU level unless --cpu (or KEI_CPU)
// asks for another one, and the choice reaches the C compiler.
#[test]
fn build_cpu_choice_reaches_the_c_compiler() {
    let dir = std::env::temp_dir().join(format!("kei-cpu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = dir.join("hello").display().to_string();
    for cpu in [None, Some("native"), Some("baseline")] {
        let mut args = vec!["build", "examples/hello.kei", "-o", bin.as_str()];
        if let Some(c) = cpu {
            args.extend(["--cpu", c]);
        }
        let (code, _, err) = kei(&args);
        assert_eq!(code, 0, "{cpu:?}: {err}");
        let o = std::process::Command::new(&bin).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout), "hello, kei\n");
    }
    if std::env::var("KEI_CC").is_err() && std::process::Command::new("zig").arg("version").output().is_ok() {
        let (code, _, err) = kei(&["build", "examples/hello.kei", "-o", bin.as_str(), "--cpu", "no_such_cpu"]);
        assert_ne!(code, 0, "an unknown CPU must not be ignored: {err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
