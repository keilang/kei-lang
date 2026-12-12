//! Package management end to end: `kei mod init`, `kei get`, `kei mod tidy`,
//! `kei.sum` verification and import rules, using a local bare git repository
//! as the "remote" (`KEI_GIT_BASE=file://...`). Requires git, z3 and a C compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let root = std::env::temp_dir().join(format!("kei-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Sandbox { root }
    }
    fn path(&self, p: &str) -> PathBuf {
        self.root.join(p)
    }
    fn write(&self, p: &str, text: &str) {
        let f = self.path(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    fn kei(&self, dir: &str, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_kei"))
            .args(args)
            .current_dir(self.path(dir))
            .env("KEI_HOME", self.path("home"))
            .env("KEI_GIT_BASE", format!("file://{}/", self.path("remote").display()))
            .output()
            .expect("run kei");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // the module cache is read-only; make it writable before removing
        let _ = Command::new("chmod").args(["-R", "u+w"]).arg(&self.root).status();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(st.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&st.stderr));
}

/// Publish `example.org/acme/mathx` with tags v1.2.0 and v1.3.0.
fn publish(sb: &Sandbox) {
    sb.write("src/kei.mod", "module example.org/acme/mathx\n\nkei 0.1\n");
    sb.write(
        "src/mathx.kei",
        "pub fn triple(x: Int) -> Int\n    requires -1000 <= x && x <= 1000\n    ensures result == 3 * x\n{\n    return x + x + x\n}\n",
    );
    let src = sb.path("src");
    git(&src, &["init", "-q"]);
    git(&src, &["add", "-A"]);
    git(&src, &["commit", "-qm", "v1.2.0"]);
    git(&src, &["tag", "v1.2.0"]);
    sb.write(
        "src/mathx.kei",
        "pub fn triple(x: Int) -> Int\n    requires -1000 <= x && x <= 1000\n    ensures result == 3 * x\n{\n    return 3 * x\n}\n",
    );
    git(&src, &["commit", "-qam", "v1.3.0"]);
    git(&src, &["tag", "v1.3.0"]);
    std::fs::create_dir_all(sb.path("remote/example.org/acme")).unwrap();
    git(&sb.root, &["clone", "-q", "--bare", "src", "remote/example.org/acme/mathx"]);
}

const APP: &str = "import \"example.org/acme/mathx\"\n\nfn main(io: Io) {\n    println(io, mathx.triple(14))\n}\n";

#[test]
fn get_tidy_sum_and_verify() {
    let sb = Sandbox::new("get");
    publish(&sb);
    std::fs::create_dir_all(sb.path("app")).unwrap();
    let (code, _, err) = sb.kei("app", &["mod", "init", "example.com/app"]);
    assert_eq!(code, 0, "{err}");
    sb.write("app/main.kei", APP);

    // missing dependency: a helpful error
    let (code, _, err) = sb.kei("app", &["check"]);
    assert_eq!(code, 1);
    assert!(err.contains("K0222") && err.contains("kei get example.org/acme/mathx"), "{err}");

    // tidy picks the latest semver tag and records a checksum
    let (code, _, err) = sb.kei("app", &["mod", "tidy"]);
    assert_eq!(code, 0, "{err}");
    let m = std::fs::read_to_string(sb.path("app/kei.mod")).unwrap();
    assert!(m.contains("example.org/acme/mathx v1.3.0"), "{m}");
    let sum = std::fs::read_to_string(sb.path("app/kei.sum")).unwrap();
    assert!(sum.starts_with("example.org/acme/mathx v1.3.0 h1:"), "{sum}");

    let (code, out, err) = sb.kei("app", &["run"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "42\n");

    // pin an older version
    let (code, _, err) = sb.kei("app", &["get", "example.org/acme/mathx@v1.2.0"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("downgraded"), "{err}");
    let (code, out, _) = sb.kei("app", &["run"]);
    assert_eq!((code, out.as_str()), (0, "42\n"));

    let (code, out, _) = sb.kei("app", &["mod", "graph"]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "example.com/app example.org/acme/mathx@v1.2.0");
    let (code, _, err) = sb.kei("app", &["mod", "verify"]);
    assert_eq!(code, 0, "{err}");

    // tamper with the cache: verification and builds refuse it
    let cached = sb.path("home/pkg/mod/example.org/acme/mathx@v1.2.0/mathx.kei");
    let _ = Command::new("chmod").args(["-R", "u+w"]).arg(sb.path("home")).status();
    let mut text = std::fs::read_to_string(&cached).unwrap();
    text.push_str("// tampered\n");
    std::fs::write(&cached, text).unwrap();
    let (code, _, err) = sb.kei("app", &["mod", "verify"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("checksum mismatch"), "{err}");
    let (code, _, err) = sb.kei("app", &["build"]);
    assert_eq!(code, 1);
    assert!(err.contains("K0224"), "{err}");
}

#[test]
fn replace_with_local_directory() {
    let sb = Sandbox::new("replace");
    sb.write("local/kei.mod", "module example.org/acme/mathx\n\nkei 0.1\n");
    sb.write(
        "local/mathx.kei",
        "pub fn triple(x: Int) -> Int\n    requires -1000 <= x && x <= 1000\n    ensures result == 3 * x\n{\n    return x * 3\n}\n",
    );
    sb.write(
        "app/kei.mod",
        &format!(
            "module example.com/app\n\nkei 0.1\n\nrequire example.org/acme/mathx v1.0.0\n\nreplace example.org/acme/mathx => {}\n",
            sb.path("local").display()
        ),
    );
    sb.write("app/main.kei", APP);
    let (code, out, err) = sb.kei("app", &["run"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "42\n");
}

#[test]
fn import_rules() {
    let sb = Sandbox::new("rules");
    sb.write("app/kei.mod", "module example.com/app\n\nkei 0.1\n");
    sb.write("app/util/util.kei", "pub fn one() -> Int { return 1 }\nfn secret() -> Int { return 2 }\n");

    // private members are not visible
    sb.write("app/main.kei", "import \"example.com/app/util\"\nfn main(io: Io) { println(io, util.secret()) }\n");
    let (code, _, err) = sb.kei("app", &["check"]);
    assert_eq!(code, 1);
    assert!(err.contains("K0201") && err.contains("only `pub` declarations"), "{err}");

    // unused imports are errors
    sb.write("app/main.kei", "import \"example.com/app/util\"\nimport \"std/math\"\nfn main(io: Io) { println(io, util.one()) }\n");
    let (code, _, err) = sb.kei("app", &["check"]);
    assert_eq!(code, 1);
    assert!(err.contains("K0223") && err.contains("std/math"), "{err}");

    // import cycles are rejected
    sb.write("app/a/a.kei", "import \"example.com/app/b\"\npub fn fa() -> Int { return b.fb() }\n");
    sb.write("app/b/b.kei", "import \"example.com/app/a\"\npub fn fb() -> Int { return a.fa() }\n");
    sb.write("app/main.kei", "import \"example.com/app/a\"\nfn main(io: Io) { println(io, a.fa()) }\n");
    let (code, _, err) = sb.kei("app", &["check"]);
    assert_eq!(code, 1);
    assert!(err.contains("K0221"), "{err}");

    // aliases and std packages
    sb.write(
        "app/main.kei",
        "import u \"example.com/app/util\"\nimport \"std/math\"\nfn main(io: Io) { println(io, math.max(u.one(), 5)) }\n",
    );
    let (code, out, err) = sb.kei("app", &["run"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "5\n");
}

#[test]
fn new_creates_a_runnable_module() {
    let sb = Sandbox::new("new");
    let (code, _, err) = sb.kei(".", &["new", "hello"]);
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = sb.kei("hello", &["run"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "hello, kei\n7\n");
}
