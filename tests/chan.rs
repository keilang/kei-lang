//! Roadmap C2: channels between the tasks of a scope (ADR 0034).
//! `let ch: Chan<T> = s.channel(n)` holds up to n values; tasks take its
//! ends as `Send<T>` / `Recv<T>` parameters. Only tasks send; the channel
//! closes when every sending task has returned, and a send fails once no
//! receiver is left. The verifier checks every sent value against T and
//! reads a received one as any value of T. `select` waits on several
//! channel operations (and optionally a time limit) and runs one arm.

use std::path::Path;
use std::process::Command;

fn kei(args: &[&str]) -> (i32, String, String) {
    let out =
        Command::new(env!("CARGO_BIN_EXE_kei")).args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR"))).output().expect("run kei");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn channels_are_proved_and_carry_every_value() {
    let (code, out, err) = kei(&["verify", "tests/chan/ok.kei", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = out + &err;
    for name in ["produce", "total", "shout", "work", "pool", "many", "early"] {
        assert!(out.contains(&format!("proved   function `{name}`")), "{name}: {out}");
    }
    // run several times: the order of values differs between runs, the totals do not
    for _ in 0..5 {
        let (code, out, err) = kei(&["run", "tests/chan/ok.kei", "--strict"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "sent 2000 total 1999000\npipeline 3000 3000 3000\nworkers 3000\npool 300 300 0\nearly 5 1\n");
    }
    // functions with channel ends are not property-tested; the rest are
    let (code, out, err) = kei(&["test", "tests/chan/ok.kei", "--strict", "-n", "50"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn a_task_that_never_returns_proves_nothing_before_its_await() {
    let (code, out, err) = kei(&["verify", "tests/chan/spin.kei"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!((out + &err).contains("cannot prove array index in bounds"));
}

#[test]
fn a_capacity_too_large_for_memory_stops_the_program() {
    let dir = std::env::temp_dir().join(format!("kei-chan-cap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.kei");
    // 2^61 + 1 values of 8 bytes: the buffer size overflows 64 bits
    std::fs::write(
        &src,
        "fn f(tx: Send<Int>) -> Bool {\n    return tx.send(1)\n}\n\n\
         fn main(io: Io) {\n    scope s {\n        let ch: Chan<Int> = s.channel(2305843009213693953)\n        let t = s.spawn(f, ch)\n        println(io, t.await)\n    }\n}\n",
    )
    .unwrap();
    let (code, out, err) = kei(&["run", src.to_str().unwrap(), "--strict"]);
    assert_eq!(code, 102, "{out}{err}");
    assert!(err.contains("out of memory"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deadlock_stops_the_program() {
    let (code, out, err) = kei(&["run", "tests/chan/deadlock.kei", "--strict"]);
    assert_eq!(code, 105, "{out}{err}");
    assert!(err.contains("kei: deadlock"), "{err}");
}

#[test]
fn a_sent_value_must_satisfy_the_element_type() {
    let dir = std::env::temp_dir().join(format!("kei-chan-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.kei");
    std::fs::write(
        &src,
        "type Small = Int where 0 <= self && self < 10\n\n\
         fn f(tx: Send<Small>, x: Int) -> Bool {\n    return tx.send(x)\n}\n\n\
         fn main(io: Io) {\n    scope s {\n        let ch: Chan<Small> = s.channel(0)\n        let t = s.spawn(f, ch, 3)\n        println(io, t.await)\n    }\n}\n",
    )
    .unwrap();
    let (code, out, err) = kei(&["verify", src.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}{err}");
    let out = out + &err;
    assert!(out.contains("sent value satisfies its type"), "{out}");
    assert!(out.contains("channel capacity is at least 1"), "{out}");
    // without the proof, both are checked when the program runs
    let (code, _, err) = kei(&["run", src.to_str().unwrap(), "--no-verify"]);
    assert_eq!(code, 101, "{err}");
    assert!(err.contains("channel capacity is at least 1"), "{err}");
    let text = std::fs::read_to_string(&src).unwrap().replace("channel(0)", "channel(1)").replace("ch, 3)", "ch, 30)");
    std::fs::write(&src, text).unwrap();
    let (code, _, err) = kei(&["run", src.to_str().unwrap(), "--no-verify"]);
    assert_eq!(code, 101, "{err}");
    assert!(err.contains("sent value satisfies its type"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn misused_channels_are_reported() {
    let cases = [
        ("err1.kei", "K0229", "only tasks send on a channel"),
        ("err2.kei", "K0229", "a channel is declared with its type"),
        ("err3.kei", "K0218", "channels can only be made in functions that take a capability"),
        ("err4.kei", "K0229", "the channel `ch` can only be received from or passed to a task"),
        ("err5.kei", "K0229", "cannot receive on a sending end"),
        ("err6.kei", "K0229", "a channel cannot be stored or passed as `Chan<Int>`"),
        ("err7.kei", "K0229", "the channel `ch` belongs to the scope `b`"),
        ("err8.kei", "K0229", "`f` cannot run as a task"),
        ("err9.kei", "K0209", "cannot bind a value of type Recv<Int> to a variable"),
        ("err10.kei", "K0229", "a channel cannot be stored or passed as `Send<Int>`"),
        // the element types must match exactly: a refinement is never lost or added
        ("err11.kei", "K0202", "expected Send<Int>, found Chan<Small>"),
        // a generic value cannot carry a channel end (or a channel) out
        ("err12.kei", "K0209", "`Send<Int>` cannot be a type argument of `wrap`"),
        // `select`
        ("err13.kei", "K0229", "each arm of `select` sends, receives, or waits"),
        ("err14.kei", "K0229", "a `select` has at most one `after_millis` arm"),
        ("err15.kei", "K0209", "`after_millis` takes a `Clock` capability"),
        ("err16.kei", "K0229", "a `select` needs an arm that sends or receives"),
        ("err17.kei", "K0229", "only tasks send on a channel"),
        ("err18.kei", "K0229", "an arm of `select` binds with `let`, not `var`"),
        // every value is made before waiting, so it cannot touch a channel
        ("err19.kei", "K0229", "a value sent by `select` cannot use a channel or a task"),
        // a task without a handle outlives the block that holds the channel
        ("err20.kei", "K0229", "the channel `ch` ends with its block, before the scope `s` waits for the task"),
    ];
    for (file, code, msg) in cases {
        let path = format!("tests/chan/{file}");
        let (status, _, err) = kei(&["check", &path]);
        assert_eq!(status, 1, "{file}: {err}");
        assert!(err.contains(code) && err.contains(msg), "{file}: {err}");
    }
}

#[test]
fn select_takes_whichever_arm_can_go_on() {
    let (code, out, err) = kei(&["verify", "tests/chan/select.kei", "--strict"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = out + &err;
    for name in ["merge", "fan_in", "deal", "dealing", "opener", "late", "timeout"] {
        assert!(out.contains(&format!("proved   function `{name}`")), "{name}: {out}");
    }
    let want = "fan-in 3000 3000 3000 4498500\ndealt 2000 2000\ntimed out\nlate 42\nopener ok, late 1\n";
    for _ in 0..5 {
        let (code, out, err) = kei(&["run", "tests/chan/select.kei", "--strict"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, want);
    }
    // checked code runs the same
    let (code, out, err) = kei(&["run", "tests/chan/select.kei", "--no-verify"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, want);
}

#[test]
fn a_select_without_a_time_limit_takes_part_in_deadlock_detection() {
    let (code, out, err) = kei(&["run", "tests/chan/deadlock_select.kei", "--strict"]);
    assert_eq!(code, 105, "{out}{err}");
    assert!(err.contains("kei: deadlock"), "{err}");
}

#[test]
fn a_waiting_time_is_never_negative() {
    let dir = std::env::temp_dir().join(format!("kei-select-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.kei");
    std::fs::write(
        &src,
        "fn main(io: Io) {\n    let ms = 0 - 5\n    scope s {\n        let ch: Chan<Int> = s.channel(1)\n        select {\n            \
         let v = ch.recv() => { println(io, \"closed\") }\n            after_millis(io, ms) => { println(io, \"late\") }\n        }\n    }\n}\n",
    )
    .unwrap();
    let (code, out, err) = kei(&["verify", src.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}{err}");
    assert!((out + &err).contains("waiting time is not negative"));
    let (code, _, err) = kei(&["run", src.to_str().unwrap(), "--no-verify"]);
    assert_eq!(code, 101, "{err}");
    assert!(err.contains("waiting time is not negative"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_select_binding_with_a_refined_type_is_checked() {
    let dir = std::env::temp_dir().join(format!("kei-select-ty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.kei");
    std::fs::write(
        &src,
        "type Yes = Bool where self\n\nfn pusher(tx: Send<Int>) -> Int {\n    select {\n        let ok: Yes = tx.send(7) => { return 1 }\n    }\n}\n\n\
         fn main(io: Io) {\n    scope s {\n        let a: Chan<Int> = s.channel(1)\n        let p = s.spawn(pusher, a)\n        println(io, p.await)\n    }\n}\n",
    )
    .unwrap();
    let (code, out, err) = kei(&["verify", src.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}{err}");
    assert!((out + &err).contains("`ok` satisfies its type"));
    // nothing receives from `a` after the body ends, so the send can fail
    let (code, _, err) = kei(&["run", src.to_str().unwrap(), "--no-verify"]);
    assert!(code == 0 || (code == 101 && err.contains("`ok` satisfies its type")), "{code} {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_channel_stays_open_while_the_body_can_still_start_senders() {
    // the first tasks often return before the last one starts
    for _ in 0..5 {
        let (code, out, err) = kei(&["run", "tests/chan/spawnloop.kei", "--strict"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "328350\n-1\n");
    }
}
