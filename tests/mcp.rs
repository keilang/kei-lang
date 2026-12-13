//! `kei mcp`: the MCP server answers over stdio and its tools give the same
//! structured results as the command line.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// Send each request (one JSON object per line) and collect the answers.
fn session(reqs: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kei"))
        .arg("mcp")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run kei mcp");
    let mut stdin = child.stdin.take().unwrap();
    for r in reqs {
        writeln!(stdin, "{r}").unwrap();
    }
    drop(stdin);
    let out = BufReader::new(child.stdout.take().unwrap());
    let replies: Vec<Value> = out.lines().map(|l| serde_json::from_str(&l.unwrap()).unwrap()).collect();
    child.wait().unwrap();
    replies
}

fn call(id: u64, name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}})
}

#[test]
fn mcp_handshake_tools_and_verify() {
    let r = session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        call(3, "kei_verify", json!({"path": "examples/verified.kei"})),
        call(4, "kei_verify", json!({"path": "examples/bugs.kei"})),
        call(5, "kei_explain", json!({"code": "K0301"})),
        json!({"jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": {"uri": "kei://docs/agents"}}),
        json!({"jsonrpc": "2.0", "id": 7, "method": "no/such"}),
    ]);
    // the notification gets no answer: 7 replies for 8 messages
    assert_eq!(r.len(), 7, "{r:?}");
    assert_eq!(r[0]["result"]["serverInfo"]["name"], "kei");
    assert!(r[0]["result"]["capabilities"]["tools"].is_object());

    let names: Vec<&str> = r[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in [
        "kei_check",
        "kei_fix",
        "kei_verify",
        "kei_test",
        "kei_check_protocol",
        "kei_cert",
        "kei_build",
        "kei_fmt",
        "kei_review",
        "kei_explain",
    ] {
        assert!(names.contains(&n), "{names:?}");
    }

    let ok = &r[2]["result"];
    assert_eq!(ok["isError"], false, "{ok}");
    assert_eq!(ok["structuredContent"]["ok"], true);

    let bad = &r[3]["result"];
    assert_eq!(bad["isError"], true);
    let diags = bad["structuredContent"]["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "K0301"), "{bad}");

    assert!(r[4]["result"]["content"][0]["text"].as_str().unwrap().starts_with("K0301"));
    assert!(r[5]["result"]["contents"][0]["text"].as_str().unwrap().contains("Never weaken a contract"));
    assert_eq!(r[6]["error"]["code"], -32601);
}

#[test]
fn mcp_refuses_paths_outside_the_directory_and_unsafe_arguments() {
    let r = session(&[
        call(1, "kei_check", json!({"path": "../../etc"})),
        call(2, "kei_check", json!({"path": "/etc/passwd"})),
        call(3, "kei_explain", json!({"code": "--help"})),
        call(4, "kei_build", json!({"path": "examples/bugs.kei", "output": "/tmp/kei-mcp-test-out"})),
    ]);
    for x in &r {
        assert!(x["error"]["message"].is_string(), "{x}");
    }
    assert!(r[0]["error"]["message"].as_str().unwrap().contains("outside"));
    // the build tool exposes no way to skip verification
    let tools = session(&[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})]);
    let build = tools[0]["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "kei_build").unwrap().clone();
    let props = build["inputSchema"]["properties"].as_object().unwrap();
    assert!(!props.contains_key("no_verify") && !props.contains_key("allow_tested"), "{build}");
}

#[test]
fn mcp_fmt_checks_without_changing_files() {
    let r = session(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}}),
        call(2, "kei_fmt", json!({"path": "examples/...", "check": true})),
    ]);
    let res = &r[1]["result"];
    assert_eq!(res["isError"], false, "{res}");
    assert_eq!(res["structuredContent"]["unformatted"], json!([]));
    assert!(res["structuredContent"]["files"].as_u64().unwrap() > 5, "{res}");
}
