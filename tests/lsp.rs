//! `kei lsp` end to end (roadmap D3): an editor session over stdio that
//! opens a file, reads the diagnostics of a failed proof, hovers, jumps to
//! definitions, applies a quick fix, saves and sees the diagnostics go away.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Lsp {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Value>,
    next_id: i64,
}

fn read_message(r: &mut BufReader<ChildStdout>) -> Option<Value> {
    let mut len = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse().ok()?;
        }
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

impl Lsp {
    fn start(dir: &Path) -> Lsp {
        Lsp::start_with(dir, Command::new(env!("CARGO_BIN_EXE_kei")))
    }

    /// `kei lsp` run by `cmd` (the kei binary, or a wrapper such as taskset).
    fn start_with(dir: &Path, mut cmd: Command) -> Lsp {
        let mut child = cmd
            .arg("lsp")
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Some(m) = read_message(&mut stdout) {
                if tx.send(m).is_err() {
                    break;
                }
            }
        });
        Lsp { child, stdin, rx, next_id: 1 }
    }

    fn send(&mut self, v: Value) {
        let body = v.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let m = self.rx.recv_timeout(Duration::from_secs(120)).expect("no reply");
            if m["id"] == json!(id) {
                return m;
            }
        }
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        loop {
            let m = self.rx.recv_timeout(Duration::from_secs(300)).expect("no diagnostics");
            if m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri {
                return m["params"]["diagnostics"].as_array().unwrap().clone();
            }
        }
    }
}

fn uri(p: &Path) -> String {
    format!("file://{}", p.canonicalize().unwrap().display())
}

fn pos(line: u32, character: u32) -> Value {
    json!({"line": line, "character": character})
}

const BROKEN: &str = "fn add(a: Int, b: Int) -> Int
    requires 0 <= a && a <= 100 && -100 <= b && b <= 100
    ensures result >= a
{
    return a + b
}

fn main(io: Io) {
    let total = add(1, 2)
    println(io, total)
}
";

#[test]
fn an_editor_session() {
    let dir = std::env::temp_dir().join(format!("kei-lsp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("main.kei");
    std::fs::write(&file, BROKEN).unwrap();
    let u = uri(&file);
    let td = json!({"uri": u});

    let mut lsp = Lsp::start(&dir);
    let init = lsp.request("initialize", json!({"processId": null, "rootUri": uri(&dir), "capabilities": {}}));
    let caps = &init["result"]["capabilities"];
    assert_eq!(caps["hoverProvider"], true, "{init}");
    assert_eq!(caps["definitionProvider"], true, "{init}");
    lsp.notify("initialized", json!({}));

    // opening the file verifies it: the postcondition fails, with a counterexample
    lsp.notify("textDocument/didOpen", json!({"textDocument": {"uri": u, "languageId": "kei", "version": 1, "text": BROKEN}}));
    let ds = lsp.diagnostics(&u);
    let d = ds.iter().find(|d| d["code"] == "K0301").unwrap_or_else(|| panic!("{ds:?}"));
    assert_eq!(d["range"]["start"], pos(2, 19), "{d}");
    let msg = d["message"].as_str().unwrap();
    assert!(msg.contains("cannot prove postcondition") && msg.contains("counterexample: "), "{msg}");
    assert!(msg.contains("confirmed by running it"), "{msg}");

    // hover shows the contract and that it is not proved
    let h = lsp.request("textDocument/hover", json!({"textDocument": td, "position": pos(8, 17)}));
    let md = h["result"]["contents"]["value"].as_str().unwrap_or_else(|| panic!("{h}"));
    assert!(md.contains("fn add(a: Int, b: Int) -> Int") && md.contains("ensures result >= a"), "{md}");
    assert!(md.contains("**not proved**"), "{md}");

    // go to definition: a function, and a local binding
    let g = lsp.request("textDocument/definition", json!({"textDocument": td, "position": pos(8, 17)}));
    assert_eq!(g["result"]["uri"], u, "{g}");
    assert_eq!(g["result"]["range"]["start"], pos(0, 3), "{g}");
    let g = lsp.request("textDocument/definition", json!({"textDocument": td, "position": pos(9, 17)}));
    assert_eq!(g["result"]["range"]["start"], pos(8, 8), "{g}");
    let g = lsp.request("textDocument/definition", json!({"textDocument": td, "position": pos(4, 15)}));
    assert_eq!(g["result"]["range"]["start"], pos(0, 15), "{g}");

    // fix the contract and save: the diagnostics are cleared and hover says proved
    let fixed = BROKEN.replace("-100 <= b", "0 <= b");
    std::fs::write(&file, &fixed).unwrap();
    lsp.notify("textDocument/didChange", json!({"textDocument": {"uri": u, "version": 2}, "contentChanges": [{"text": fixed}]}));
    lsp.notify("textDocument/didSave", json!({"textDocument": td}));
    assert_eq!(lsp.diagnostics(&u), Vec::<Value>::new());
    let h = lsp.request("textDocument/hover", json!({"textDocument": td, "position": pos(8, 17)}));
    assert!(h["result"]["contents"]["value"].as_str().unwrap().contains("**proved**"), "{h}");

    // a habit from another language: the diagnostic carries a quick fix
    let habit = fixed.replace("let total = add(1, 2)", "let mut total = add(1, 2)");
    std::fs::write(&file, &habit).unwrap();
    lsp.notify("textDocument/didSave", json!({"textDocument": td}));
    let ds = lsp.diagnostics(&u);
    assert_eq!(ds.len(), 1, "{ds:?}");
    let line = ds[0]["range"]["start"]["line"].clone();
    let a = lsp.request(
        "textDocument/codeAction",
        json!({"textDocument": td, "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 0}}, "context": {"diagnostics": ds}}),
    );
    let action = &a["result"][0];
    assert_eq!(action["kind"], "quickfix", "{a}");
    let edits = action["edit"]["changes"][&u].as_array().unwrap();
    assert_eq!(edits[0]["range"]["start"]["line"], 8, "{a}");
    assert_eq!(edits[0]["newText"], "var ", "{a}");

    let s = lsp.request("shutdown", Value::Null);
    assert!(s.get("error").is_none(), "{s}");
    lsp.notify("exit", Value::Null);
    let status = lsp.child.wait().unwrap();
    assert!(status.success());
    std::fs::remove_dir_all(&dir).ok();
}

/// Saving a file of the compiler (a package of a module) gives its
/// diagnostics quickly once the proofs are cached.
#[test]
fn saving_a_compiler_file_is_fast() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // warm the proof cache the way a developer's machine is warm
    let o = Command::new(env!("CARGO_BIN_EXE_kei")).args(["verify", "compiler/check"]).current_dir(root).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let file = root.join("compiler/check/check.kei");
    let u = uri(&file);
    let mut lsp = Lsp::start(root);
    lsp.request("initialize", json!({"processId": null, "capabilities": {}}));
    let text = std::fs::read_to_string(&file).unwrap();
    lsp.notify("textDocument/didOpen", json!({"textDocument": {"uri": u, "languageId": "kei", "version": 1, "text": text}}));
    lsp.diagnostics(&u);
    let t = Instant::now();
    lsp.notify("textDocument/didSave", json!({"textDocument": {"uri": u}}));
    assert_eq!(lsp.diagnostics(&u), Vec::<Value>::new());
    let took = t.elapsed();
    eprintln!("compiler/check: diagnostics {took:?} after saving");
    // the roadmap's goal is 1 second; CI runners are a few times slower
    assert!(took < Duration::from_secs(5), "{took:?}");
    lsp.request("shutdown", Value::Null);
    lsp.notify("exit", Value::Null);
    lsp.child.wait().unwrap();
}

/// On one CPU the server still answers while a file is being analyzed: the
/// analysis runs in child processes, and waiting on them must not stop the
/// part that answers requests (ADR 0071, R6d17).
#[test]
fn answers_while_it_analyzes_on_one_cpu() {
    let dir = std::env::temp_dir().join(format!("kei-lsp-cpu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("main.kei");
    std::fs::write(&file, BROKEN).unwrap();
    let u = uri(&file);
    let pinned = cfg!(target_os = "linux") && Command::new("taskset").arg("--version").output().is_ok_and(|o| o.status.success());
    let cmd = if pinned {
        let mut c = Command::new("taskset");
        c.args(["-c", "0", env!("CARGO_BIN_EXE_kei")]);
        c
    } else {
        Command::new(env!("CARGO_BIN_EXE_kei"))
    };
    let mut lsp = Lsp::start_with(&dir, cmd);
    lsp.request("initialize", json!({"processId": null, "capabilities": {}}));
    lsp.notify("textDocument/didOpen", json!({"textDocument": {"uri": u, "languageId": "kei", "version": 1, "text": BROKEN}}));
    // the hover is answered before the analysis it does not wait for ends
    let id = lsp.next_id;
    lsp.next_id += 1;
    lsp.send(json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": {"textDocument": {"uri": u}, "position": pos(8, 17)}}));
    let first = lsp.rx.recv_timeout(Duration::from_secs(120)).expect("no answer");
    assert_eq!(first["id"], json!(id), "the hover waited for the analysis: {first}");
    assert!(!lsp.diagnostics(&u).is_empty());
    lsp.request("shutdown", Value::Null);
    lsp.notify("exit", Value::Null);
    assert!(lsp.child.wait().unwrap().success());
    std::fs::remove_dir_all(&dir).ok();
}

/// The VS Code extension's files parse, and its grammar highlights every
/// keyword of the lexer.
#[test]
fn the_vscode_grammar_knows_every_keyword() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("editors/vscode");
    for f in ["package.json", "language-configuration.json", "syntaxes/kei.tmLanguage.json"] {
        let text = std::fs::read_to_string(root.join(f)).unwrap();
        serde_json::from_str::<Value>(&text).unwrap_or_else(|e| panic!("{f}: {e}"));
    }
    let grammar = std::fs::read_to_string(root.join("syntaxes/kei.tmLanguage.json")).unwrap();
    let lex = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("compiler/lex/lex.kei")).unwrap();
    let kws = &lex[lex.find("let kws = [").unwrap()..];
    let kws = &kws[..kws.find(']').unwrap()];
    let mut n = 0;
    for w in kws.split('"').skip(1).step_by(2) {
        assert!(grammar.contains(&format!("|{w}|")) || grammar.contains(&format!("({w}|")) || grammar.contains(&format!("|{w})")), "{w}");
        n += 1;
    }
    assert!(n > 20, "{n}");
}
