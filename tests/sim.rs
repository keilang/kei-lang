//! Roadmap C4: deterministic simulation (ADR 0057). `kei test --simulate`
//! builds the package's `main` for a scheduler that runs every task as a
//! fiber on one thread and picks the next one with a seeded generator, with
//! a virtual clock and an in-memory network, and runs it once per seed. The
//! same seed replays the same interleaving; a failing seed is reported with
//! the command that replays it.

use std::path::Path;
use std::process::Command;

fn kei_env(args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_kei"));
    c.args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR")));
    for (k, v) in env {
        c.env(k, v);
    }
    let out = c.output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn kei(args: &[&str]) -> (i32, String, String) {
    kei_env(args, &[])
}

fn json(args: &[&str]) -> serde_json::Value {
    let (_, out, err) = kei(args);
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}{err}"))
}

#[test]
fn a_race_is_found_and_its_seed_replays_it() {
    // two clients read the balance and write it back: some interleavings
    // let both withdraw from an account that covers only one
    let (code, out, err) = kei(&["test", "tests/sim/race", "--simulate", "-n", "10000", "--seed", "1"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("error[K0402]: simulation failed with seed"), "{err}");
    assert!(err.contains("overdrawn: withdrew 140 from an account of 100"), "{err}");
    let seed: u64 = err.split("with seed ").nth(1).and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse().ok()).expect(&err);
    assert!(err.contains(&format!("reproduce: kei test tests/sim/race --simulate --seed {seed} -n 1")), "{err}");
    // the seed replays the same interleaving, every time
    let s = seed.to_string();
    let a = json(&["test", "tests/sim/race", "--simulate", "--seed", &s, "-n", "1", "--json"]);
    let b = json(&["test", "tests/sim/race", "--simulate", "--seed", &s, "-n", "1", "--json"]);
    assert_eq!(a["ok"], false, "{a}");
    assert_eq!(a["failure"]["seed"], seed);
    assert_eq!(a["failure"]["status"], 1);
    assert_eq!(a["failure"]["schedule"], b["failure"]["schedule"], "{a}\n{b}");
    assert_eq!(a["failure"]["steps"], b["failure"]["steps"]);
}

#[test]
fn the_fixed_protocol_passes_every_seed() {
    let (code, out, err) = kei(&["test", "tests/sim/atomic", "--simulate", "-n", "10000", "--seed", "1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("pass    simulation of `main` (10000 seeds from 1;"), "{err}");
}

#[test]
fn the_same_seed_gives_the_same_interleaving() {
    let mut orders = std::collections::BTreeSet::new();
    for seed in 0..30u64 {
        let s = seed.to_string();
        let a = json(&["test", "tests/sim/order", "--simulate", "--seed", &s, "-n", "1", "--json"]);
        let b = json(&["test", "tests/sim/order", "--simulate", "--seed", &s, "-n", "1", "--json"]);
        assert_eq!(a["ok"], true, "{a}");
        assert_eq!(a["run"]["stdout"], b["run"]["stdout"], "seed {seed}");
        assert_eq!(a["run"]["schedule"], b["run"]["schedule"], "seed {seed}");
        let order = a["run"]["stdout"].as_str().unwrap().trim().to_string();
        let mut sorted: Vec<char> = order.chars().collect();
        sorted.sort();
        assert_eq!(sorted.iter().collect::<String>(), "123", "{order}");
        orders.insert(order);
    }
    // different seeds try different orders
    assert!(orders.len() >= 3, "{orders:?}");
}

#[test]
fn time_is_virtual() {
    // hours of sleeping and a select's time limit take no real time, and
    // every duration is exact
    let t0 = std::time::Instant::now();
    let (code, out, err) = kei(&["test", "tests/sim/clock", "--simulate", "--seed", "3", "-n", "1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "woke: 1000 60000 3600000 timeout@3600500\ntook 10800000 ms\nwall advanced 10800000 ms\n");
    let (code, out, err) = kei(&["test", "tests/sim/clock", "--simulate", "-n", "200"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(t0.elapsed().as_secs() < 60);
}

#[test]
fn a_server_and_its_clients_run_on_the_simulated_network() {
    // std/http's server (one task per connection) and client over the
    // in-memory network, which splits reads and writes at random points
    let (code, out, err) = kei(&["test", "tests/sim/http", "--simulate", "-n", "300", "--seed", "0"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = kei(&["test", "tests/sim/http", "--simulate", "-n", "1", "--seed", "5"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "3 answers\n");
}

#[test]
fn time_passes_while_every_task_only_polls() {
    // the body polls a channel with a zero time limit while the producer
    // sleeps; std/rand and std/crypto read the seed
    let (code, out, err) = kei(&["test", "tests/sim/poll", "--simulate", "--seed", "1", "-n", "1"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.starts_with("got 7 after 5 ms\nrand "), "{out}");
    let (_, again, _) = kei(&["test", "tests/sim/poll", "--simulate", "--seed", "1", "-n", "1"]);
    assert_eq!(out, again);
    let (_, other, _) = kei(&["test", "tests/sim/poll", "--simulate", "--seed", "2", "-n", "1"]);
    assert_ne!(out, other);
    let (code, out, err) = kei(&["test", "tests/sim/poll", "--simulate", "-n", "200"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn light_task_cases_hold_for_every_seed() {
    // the cases tests/lighttask checks on one real thread: a timed-out read
    // is Pending whatever other tasks saw meanwhile, two readers both wake
    for seed in 0..20u64 {
        let s = seed.to_string();
        let (code, out, err) = kei(&["test", "tests/lighttask", "--simulate", "--seed", &s, "-n", "1"]);
        assert_eq!(code, 0, "{out}{err}");
        let mut lines: Vec<&str> = out.lines().filter(|l| !l.starts_with("r1 ") && !l.starts_with("r2 ")).collect();
        lines.sort();
        assert_eq!(lines, ["dial ok", "dial ok", "dial ok", "eof closed", "got 100", "idle pending"], "seed {seed}: {out}");
        // the sender ignores a short write, so a reader may see only one byte
        assert!(out.contains("r1 ") && out.contains("r2 "), "{out}");
    }
}

#[test]
fn existing_concurrent_programs_run_unchanged() {
    // what a program prints does not depend on the interleaving here
    for p in ["tests/chan/ok.kei", "tests/chan/select.kei", "tests/scope/ok.kei"] {
        let (code, out, err) = kei(&["test", p, "--simulate", "-n", "20"]);
        assert_eq!(code, 0, "{p}: {out}{err}");
    }
}

#[test]
fn deadlocks_and_endless_runs_fail() {
    let (code, _, err) = kei(&["test", "tests/chan/deadlock.kei", "--simulate", "-n", "5"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("every task waits for another (deadlock)"), "{err}");
    // the clock stands still while a task runs: waiting for it to move in a
    // loop never ends, and the step limit stops the run
    let dir = std::env::temp_dir().join(format!("kei-sim-spin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("spin.kei");
    std::fs::write(
        &f,
        "import \"std/time\"\n\nfn main(io: Io) {\n    let t = time.monotonic_millis(io)\n    while time.monotonic_millis(io) == t\n        decreases *\n    {\n    }\n}\n",
    )
    .unwrap();
    let (code, _, err) = kei_env(&["test", f.to_str().unwrap(), "--simulate", "-n", "1"], &[("KEI_SIM_STEPS", "5000")]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("the program did not finish"), "{err}");
    assert!(err.contains("did not finish within 5000 scheduling steps"), "{err}");
    // the run's report is found even after output without a newline
    let f = dir.join("nonl.kei");
    std::fs::write(&f, "import \"std/os\"\n\nfn main(io: Io) {\n    os.eprint(io, \"no newline\")\n}\n").unwrap();
    let v = json(&["test", f.to_str().unwrap(), "--simulate", "-n", "1", "--json"]);
    assert_eq!(v["run"]["stderr"], "no newline", "{v}");
    assert_eq!(v["run"]["schedule"].as_str().map(|s| s.len()), Some(16), "{v}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_package_without_main_is_refused() {
    let (code, _, err) = kei(&["test", "std/strings", "--simulate"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("K0211"), "{err}");
}
