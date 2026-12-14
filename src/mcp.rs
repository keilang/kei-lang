//! `kei mcp`: a Model Context Protocol server over stdio.
//!
//! AI agents call the compiler through tools (`kei_check`, `kei_fix`, `kei_verify`,
//! `kei_test`, `kei_check_protocol`, `kei_cert`, `kei_build`, `kei_fmt`, `kei_review`, `kei_explain`) and read the language
//! documents as resources. Each tool runs this same executable as a child
//! process with `--json`, so a tool gives exactly the answer the command line
//! gives, and a crash in one call cannot take the server down.
//!
//! Safety defaults (the server is meant to be driven by agents):
//! - paths must stay inside the directory the server was started in;
//! - every tool runs in strict mode (`--strict`): no escape hatches, and
//!   `property` declarations must be proved, so an agent cannot weaken the
//!   guarantee by itself.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The protocol revision this server implements; newer clients are answered
/// with it and may downgrade.
const PROTOCOL: &str = "2025-06-18";

const DOCS: &[(&str, &str, &str)] = &[
    ("kei://docs/agents", "AGENTS.md: how to write Kei as an AI agent", include_str!("../AGENTS.md")),
    ("kei://docs/language", "Kei language reference", include_str!("../docs/03-language.md")),
    ("kei://docs/packages", "Modules, packages and imports", include_str!("../docs/04-packages.md")),
    ("kei://docs/concept", "Language concept and design principles", include_str!("../docs/02-concept.md")),
];

/// `kei spec` as a resource: generated, so it is not in `DOCS`.
const SPEC: (&str, &str) = ("kei://spec", "The complete language reference for models, with proof patterns (`kei spec`)");

fn resource_text(uri: &str) -> Option<String> {
    if uri == SPEC.0 {
        return Some(crate::spec::text());
    }
    DOCS.iter().find(|(u, _, _)| *u == uri).map(|(_, _, t)| t.to_string())
}

pub fn serve() -> i32 {
    let root = match std::env::current_dir().and_then(|d| d.canonicalize()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("kei mcp: cannot read the working directory: {e}");
            return 2;
        }
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&root, &msg),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(r) = reply {
            if writeln!(stdout, "{r}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
    0
}

fn error(id: Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
}

fn result(id: Value, r: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": r})
}

/// Answer one JSON-RPC message; notifications get no answer.
fn handle(root: &Path, msg: &Value) -> Option<Value> {
    let method = msg["method"].as_str().unwrap_or("");
    let Some(id) = msg.get("id").cloned() else {
        return None; // notification (e.g. notifications/initialized)
    };
    let params = &msg["params"];
    Some(match method {
        "initialize" => result(
            id,
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {}, "resources": {}},
                "serverInfo": {"name": "kei", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Kei is a language whose contracts (requires/ensures/invariant/decreases) are proved by an SMT solver. \
            Workflow: write contracts first, then the body; run kei_check, then kei_verify. A failed proof returns a counterexample \
            (argument and local values): fix the code or strengthen a loop invariant, never weaken the contract to make a proof pass. \
            Read kei://spec (the language reference with proof patterns) and kei://docs/agents before writing Kei."
            }),
        ),
        "ping" => result(id, json!({})),
        "tools/list" => result(id, json!({"tools": tools()})),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(root, name, &args) {
                Ok(r) => result(id, r),
                Err(m) => error(id, -32602, &m),
            }
        }
        "resources/list" => result(
            id,
            json!({"resources": std::iter::once(SPEC)
                .chain(DOCS.iter().map(|(uri, name, _)| (*uri, *name)))
                .map(|(uri, name)| json!({"uri": uri, "name": name, "mimeType": "text/markdown"}))
                .collect::<Vec<_>>()}),
        ),
        "resources/read" => {
            let uri = params["uri"].as_str().unwrap_or("");
            match resource_text(uri) {
                Some(text) => result(id, json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": text}]})),
                None => error(id, -32002, &format!("unknown resource `{uri}`")),
            }
        }
        _ => error(id, -32601, &format!("method not found: {method}")),
    })
}

fn path_schema() -> Value {
    json!({"type": "string", "description": "A .kei file or a package directory, relative to the server's directory; `dir/...` means every package below dir. Default: ."})
}

fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "kei_check",
            "description": "Parse and type-check a Kei file or package. Returns {ok, diagnostics}; each diagnostic has a stable code (see kei_explain), file, line, column and message.",
            "inputSchema": {"type": "object", "properties": {"path": path_schema()}},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_verify",
            "description": "Prove every contract with the SMT solver, in strict mode (array bounds, overflow, division by zero, match exhaustiveness, requires/ensures, invariants, termination). Returns {ok, functions, diagnostics}; a failed obligation carries a counterexample with the values of arguments and locals.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "timeout_ms": {"type": "integer", "minimum": 1, "maximum": 10000, "description": "Per-obligation solver timeout in ms (default and maximum 10000; strict mode refuses more)."},
                "spec_check": {"type": "boolean", "description": "Check the contracts instead of the bodies: contradictory requires (K0304, error), ensures that follow from the requires alone (K0305) and body mutations that still verify (K0306, with each function's spec_strength). Slower: every proved body is re-proved with up to 12 mutations."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_fix",
            "description": "Apply the machine-applicable fixes of check errors (`let mut` to `var`, `x += 1`, a misspelled name, a type name from another language, a missing `decreases`, an unused import, ...), one at a time, keeping each only if its error goes away. Never changes contracts. Returns {applied, diagnostics, ok}; with dry_run, {fixes} without writing.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "dry_run": {"type": "boolean", "description": "Only list the fixes; do not write files."}
            }},
            "annotations": {"readOnlyHint": false, "destructiveHint": false}
        }),
        json!({
            "name": "kei_test",
            "description": "Property-based tests generated from the contracts: boundary values, SMT-solved inputs and random inputs; failures are shrunk. Returns {ok, seed, results}.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "cases": {"type": "integer", "minimum": 1, "maximum": 100000, "description": "Cases per function (default 1000)."},
                "seed": {"type": "integer", "minimum": 0, "description": "Random seed (default 42); the same seed reproduces the same run."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_check_protocol",
            "description": "Explore the states of every `protocol` breadth first from its initial state: an invariant that fails or an action whose contract fails comes back as K0232 with the shortest trace of actions; an action never taken is K0233 (nothing about it was checked); a guard that no invariant needs is the warning K0234 (from a mutant that ignores the guard). Every `actor ... implements P` is run on random action sequences that P allows, side by side with P: a sequence after which the actor's view differs from P's state, or an action fails, is K0236 with the shrunk trace and the variables that differ. Returns {ok, protocols, actors, diagnostics}.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "depth": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Longest trace explored, in actions (default 10)."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_cert",
            "description": "Verification certificate: the assurance level of every function (proved+tested, proved, proved(lean)+tested, proved(lean), tested, failed, unverified) and the trusted base (externs).",
            "inputSchema": {"type": "object", "properties": {"path": path_schema()}},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_build",
            "description": "Verify, then compile the package's main to a static native binary. The build is refused unless every function is proved; verification cannot be skipped from this tool.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "output": {"type": "string", "description": "Output file, relative to the server's directory (default: the package name)."}
            }},
            "annotations": {"readOnlyHint": false, "destructiveHint": false}
        }),
        json!({
            "name": "kei_fmt",
            "description": "Lay out Kei source in the one standard style (only white space changes; comments are kept). A directory is formatted recursively. Returns {formatted|unformatted, files, diagnostics}; source that does not parse is reported and left untouched.",
            "inputSchema": {"type": "object", "properties": {
                "path": path_schema(),
                "check": {"type": "boolean", "description": "Only list the files that need formatting; change nothing (default false)."}
            }},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true}
        }),
        json!({
            "name": "kei_review",
            "description": "What a human has to read in the current change, compared with the merge base of a git ref: changed or new interface contracts, changed spec definitions (with the contracts that use them), removed functions, lowered assurance, new escapes and trusted externs, and code that is not proved. Proved implementation changes under unchanged contracts are listed as machine-checked. Run it before handing work back and put the markdown in the pull request.",
            "inputSchema": {"type": "object", "properties": {
                "base": {"type": "string", "description": "Git ref to compare with (default origin/main, else main)."},
                "paths": {"type": "array", "items": {"type": "string"}, "description": "Packages to review (default: those with changed .kei files)."},
                "markdown": {"type": "boolean", "description": "Return Markdown for a pull request instead of JSON (default false)."}
            }},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "kei_explain",
            "description": "Explain a diagnostic code such as K0301, with typical fixes.",
            "inputSchema": {"type": "object", "properties": {"code": {"type": "string", "pattern": "^K[0-9]{4}$"}}, "required": ["code"]},
            "annotations": {"readOnlyHint": true}
        }),
    ]
}

/// Resolve a path argument and refuse anything outside `root`.
fn inside(root: &Path, p: &str) -> Result<String, String> {
    let (base, dots) = match p.strip_suffix("/...") {
        Some(b) => (if b.is_empty() { "." } else { b }, true),
        None if p == "..." => (".", true),
        None => (p, false),
    };
    let full = root.join(base);
    // an output file may not exist yet: check its parent directory instead
    let probe = if full.exists() { full.clone() } else { full.parent().map(Path::to_path_buf).unwrap_or_else(|| full.clone()) };
    let canon = probe.canonicalize().map_err(|_| format!("no such file or directory: {p}"))?;
    if !canon.starts_with(root) {
        return Err(format!("path `{p}` is outside the server's directory {}", root.display()));
    }
    let resolved: PathBuf = if full.exists() { canon } else { canon.join(full.file_name().unwrap_or_default()) };
    let s = resolved.display().to_string();
    Ok(if dots { format!("{s}/...") } else { s })
}

fn call(root: &Path, name: &str, args: &Value) -> Result<Value, String> {
    let path = || inside(root, args["path"].as_str().unwrap_or("."));
    let mut argv: Vec<String> = match name {
        "kei_check" => vec!["check".into(), path()?, "--json".into(), "--strict".into()],
        "kei_verify" => {
            let mut v = vec!["verify".into(), path()?, "--json".into(), "--strict".into()];
            if let Some(t) = args["timeout_ms"].as_u64() {
                v.extend(["--timeout".into(), t.clamp(1, 10000).to_string()]);
            }
            if args["spec_check"].as_bool() == Some(true) {
                v.push("--spec-check".into());
            }
            v
        }
        "kei_fix" => {
            let mut v = vec!["fix".into(), path()?, "--json".into()];
            if args["dry_run"].as_bool() == Some(true) {
                v.push("--dry-run".into());
            }
            v
        }
        "kei_test" => {
            let mut v = vec!["test".into(), path()?, "--json".into(), "--strict".into()];
            if let Some(n) = args["cases"].as_u64() {
                v.extend(["-n".into(), n.clamp(1, 100000).to_string()]);
            }
            if let Some(s) = args["seed"].as_u64() {
                v.extend(["--seed".into(), s.to_string()]);
            }
            v
        }
        "kei_check_protocol" => {
            let mut v = vec!["check-protocol".into(), path()?, "--json".into(), "--strict".into()];
            if let Some(d) = args["depth"].as_u64() {
                v.extend(["--depth".into(), d.clamp(1, 1000).to_string()]);
            }
            v
        }
        "kei_cert" => vec!["cert".into(), path()?, "--strict".into()],
        "kei_build" => {
            let mut v = vec!["build".into(), path()?, "--json".into(), "--strict".into()];
            if let Some(o) = args["output"].as_str() {
                // a binary must not replace source, module files or a
                // frozen-contract record (roadmap X5)
                let name = Path::new(o).file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if name == "kei.mod" || name == "kei.sum" || [".kei", ".spec", ".json"].iter().any(|x| name.ends_with(x)) {
                    return Err(format!("output `{o}` would overwrite a source, module or record file"));
                }
                v.extend(["-o".into(), inside(root, o)?]);
            }
            v
        }
        "kei_fmt" => {
            let mut v = vec!["fmt".into(), path()?, "--json".into()];
            if args["check"].as_bool().unwrap_or(false) {
                v.push("--check".into());
            }
            v
        }
        "kei_review" => {
            let mut v = vec!["review".into(), if args["markdown"].as_bool().unwrap_or(false) { "--markdown" } else { "--json" }.into()];
            if let Some(b) = args["base"].as_str() {
                if b.starts_with('-') || b.is_empty() {
                    return Err(format!("`{b}` is not a git ref"));
                }
                v.extend(["--base".into(), b.into()]);
            }
            for p in args["paths"].as_array().into_iter().flatten() {
                let full = inside(root, p.as_str().unwrap_or(""))?;
                let rel = Path::new(&full).strip_prefix(root).map(|r| r.display().to_string()).unwrap_or(full);
                v.push(if rel.is_empty() { ".".into() } else { rel });
            }
            v
        }
        "kei_explain" => {
            let code = args["code"].as_str().unwrap_or("");
            if !(code.len() == 5 && code.starts_with('K') && code[1..].bytes().all(|b| b.is_ascii_digit())) {
                return Err(format!("`{code}` is not a diagnostic code (expected K followed by 4 digits)"));
            }
            vec!["explain".into(), code.into()]
        }
        _ => return Err(format!("unknown tool `{name}`")),
    };
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the kei executable: {e}"))?;
    let out = Command::new(exe).args(argv.drain(..)).current_dir(root).output().map_err(|e| format!("cannot run kei: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let ok = out.status.success();
    // The structured answer is the command's JSON; human-readable notes from
    // stderr (e.g. why a build was refused) are passed along beside it.
    let mut content = vec![];
    if !stdout.is_empty() {
        content.push(json!({"type": "text", "text": stdout}));
    }
    if !stderr.is_empty() {
        content.push(json!({"type": "text", "text": stderr}));
    }
    if content.is_empty() {
        content.push(json!({"type": "text", "text": if ok { "ok" } else { "failed" }}));
    }
    let mut r = json!({"content": content, "isError": !ok});
    if let Ok(v) = serde_json::from_str::<Value>(&stdout) {
        if v.is_object() {
            r["structuredContent"] = v;
        }
    }
    Ok(r)
}
