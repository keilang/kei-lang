//! `kei check-protocol` (roadmap V7, ADR 0039): build the protocol explorer
//! (`explore.rs`), run it on every protocol, and turn its answers into
//! diagnostics and certificate entries.

use crate::ast::*;
use crate::diag::{Diag, Span};
use serde_json::{json, Value};
use std::process::Command;

/// Default bound on the length of a trace, and on the number of states.
pub const DEFAULT_DEPTH: u64 = 10;
pub const DEFAULT_MAX_STATES: u64 = 1_000_000;

/// What the explorer found for one protocol.
pub struct Outcome {
    pub name: String,
    pub span: Span,
    /// the explorer's JSON answer for the protocol as written
    pub run: Value,
    /// per action with guards: (action, whether some invariant or contract
    /// failed once the action ignored its guards)
    pub mutants: Vec<(String, bool)>,
}

impl Outcome {
    pub fn violated(&self) -> bool {
        self.run["status"] != "ok"
    }
    /// Actions that were never taken.
    pub fn untaken(&self) -> Vec<String> {
        match self.run["actions"].as_object() {
            Some(m) => m.iter().filter(|(_, n)| n.as_u64() == Some(0)).map(|(k, _)| k.clone()).collect(),
            None => vec![],
        }
    }
}

/// Explore every protocol of `prog` to `depth` actions. With `mutants`, also
/// run each action without its guards (only for a protocol that holds).
pub fn run(prog: &Program, depth: u64, max_states: u64, mutants: bool) -> Result<Vec<Outcome>, String> {
    if prog.protocols.is_empty() {
        return Ok(vec![]);
    }
    let cprog = crate::c_program(&crate::codegen::erase_ghosts(prog));
    let mut cg = crate::codegen::Cg::new(&cprog, crate::codegen::Mode::Checked);
    cg.program();
    let mut c = cg.finish();
    c.push_str(crate::codegen::HARNESS_PRELUDE);
    c.push_str(&crate::codegen::harness_types(&cprog));
    c.push_str(&crate::explore::explorer(&cprog)?);
    let dir = crate::work_dir();
    let c_path = dir.join("explore.c");
    let exe = dir.join("explore");
    std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
    crate::compile_c(&c_path, &exe, None, None, "-O1")?;
    let call = |pi: usize, mutant: i64| -> Result<Value, String> {
        let out = Command::new(&exe)
            .args([pi.to_string(), depth.to_string(), mutant.to_string(), max_states.to_string()])
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().last().unwrap_or("");
        serde_json::from_str(line).map_err(|_| {
            format!(
                "the protocol explorer stopped without an answer ({}){}",
                out.status,
                String::from_utf8_lossy(&out.stderr).lines().next().map(|l| format!(": {l}")).unwrap_or_default()
            )
        })
    };
    let mut res = vec![];
    for (pi, pr) in prog.protocols.iter().enumerate() {
        let r = call(pi, -1)?;
        let mut ms = vec![];
        if mutants && r["status"] == "ok" {
            for (ai, a) in pr.actions.iter().enumerate() {
                let guarded = prog.find_fn(&a.func).is_some_and(|f| f.requires.len() > a.generated_requires(pr.invariants.len()));
                if guarded {
                    let m = call(pi, ai as i64)?;
                    ms.push((a.label.clone(), m["status"] != "ok"));
                }
            }
        }
        res.push(Outcome { name: pr.name.clone(), span: pr.span, run: r, mutants: ms });
    }
    Ok(res)
}

/// One step of a trace: `name(args)` and the state, or only what changed.
fn render_trace(trace: &[Value]) -> String {
    let mut o = String::new();
    let mut prev: Option<&serde_json::Map<String, Value>> = None;
    for (i, st) in trace.iter().enumerate() {
        let args: Vec<String> =
            st["args"].as_object().map(|m| m.iter().map(|(k, v)| format!("{k}: {}", plain(v))).collect()).unwrap_or_default();
        let head = if st["action"] == "init" {
            "init".to_string()
        } else {
            format!("{}({})", st["action"].as_str().unwrap_or(""), args.join(", "))
        };
        let state = st["state"].as_object();
        let shown: Vec<String> = match state {
            Some(m) => {
                m.iter().filter(|(k, v)| prev.is_none_or(|p| p.get(*k) != Some(*v))).map(|(k, v)| format!("{k} = {}", plain(v))).collect()
            }
            None => vec![],
        };
        let changes = if shown.is_empty() { "(no change)".to_string() } else { shown.join(", ") };
        o.push_str(&format!("\n  {i:>3}  {head:<28} {changes}"));
        prev = state;
    }
    o
}

/// A value as JSON, with enum variants (strings) without quotes.
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(xs) => format!("[{}]", xs.iter().map(plain).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!("{{{}}}", m.iter().map(|(k, x)| format!("{k}: {}", plain(x))).collect::<Vec<_>>().join(", ")),
        o => o.to_string(),
    }
}

/// Errors for violations and actions never taken; warnings for guards
/// that no invariant needs.
pub fn diags(res: &[Outcome], depth: u64) -> Vec<Diag> {
    let mut out = vec![];
    for r in res {
        let v = &r.run;
        if r.violated() {
            let steps = v["trace"].as_array().map(|t| t.len().saturating_sub(1)).unwrap_or(0);
            let name = v["name"].as_str().unwrap_or("");
            let what = match v["kind"].as_str().unwrap_or("") {
                "invariant" => format!("invariant `{name}` is violated after {steps} action(s)"),
                "init" => format!("the initial state cannot be built: {}", v["message"].as_str().unwrap_or("")),
                _ => format!("action `{name}` fails after {steps} earlier action(s): {}", v["message"].as_str().unwrap_or("")),
            };
            let trace = v["trace"].as_array().map(|t| render_trace(t)).unwrap_or_default();
            out.push(Diag::error("K0232", r.span, format!("protocol `{}`: {what}; the shortest trace:{trace}", r.name)).with_hint(
                "each line is an action and the state variables it changed; fix the protocol, or the invariant if it asks too much",
            ));
            continue;
        }
        for a in r.untaken() {
            out.push(
                Diag::error(
                    "K0233",
                    r.span,
                    format!("protocol `{}`: action `{a}` is never taken within {depth} actions, so nothing about it was checked", r.name),
                )
                .with_hint("its guards never hold in a reachable state: fix them, or raise --depth if it needs a longer run"),
            );
        }
        for (a, caught) in &r.mutants {
            if !caught {
                let mut d = Diag::error(
                    "K0234",
                    r.span,
                    format!(
                        "protocol `{}`: with the guards of action `{a}` removed, every invariant still holds within {depth} actions",
                        r.name
                    ),
                )
                .with_hint("no invariant depends on those guards: an invariant may be missing, or the guards are not needed");
                d.severity = "warning";
                out.push(d);
            }
        }
    }
    out
}

/// The certificate entry of each protocol.
pub fn summary(res: &[Outcome], depth: u64) -> Value {
    Value::Array(
        res.iter()
            .map(|r| {
                let v = &r.run;
                json!({
                    "name": r.name,
                    "status": if r.violated() { "violated" } else if !r.untaken().is_empty() { "vacuous" } else { "explored" },
                    "depth": depth,
                    "reached": v["depth"],
                    "states": v["states"],
                    "complete": v["complete"].as_bool().unwrap_or(false),
                    "actions": v["actions"],
                    "mutants": r.mutants.len(),
                    "mutants_caught": r.mutants.iter().filter(|(_, c)| *c).count(),
                })
            })
            .collect(),
    )
}

/// The summary line of one protocol, for the text output.
pub fn line(r: &Outcome, depth: u64) -> String {
    let v = &r.run;
    if r.violated() || !r.untaken().is_empty() {
        return format!("  FAIL    protocol `{}`", r.name);
    }
    let reach = if v["complete"] == true {
        format!("all {} reachable states", v["states"])
    } else if v["truncated"] == true {
        format!("{} states (state limit reached)", v["states"])
    } else {
        format!("{} states within {depth} actions", v["states"])
    };
    let caught = r.mutants.iter().filter(|(_, c)| *c).count();
    format!("  ok      protocol `{}`: invariants hold in {reach}; guard mutants caught {caught}/{}", r.name, r.mutants.len())
}

/// `kei check-protocol [path] [--depth N] [--max-states N] [--json]`.
pub fn cmd(prog: &Program, files: &[String], depth: u64, max_states: u64, json_out: bool) -> i32 {
    let res = match run(prog, depth, max_states, true) {
        Ok(r) => r,
        Err(e) => {
            let mut d = [Diag::error("K0501", Default::default(), e)];
            crate::emit(&mut d, files, json_out, json!({}));
            return 1;
        }
    };
    let mut ds = diags(&res, depth);
    let ok = !ds.iter().any(|d| d.severity == "error");
    if !json_out {
        if res.is_empty() {
            println!("no protocol");
        }
        for r in &res {
            println!("{}", line(r, depth));
        }
    }
    crate::emit(&mut ds, files, json_out, json!({ "protocols": summary(&res, depth), "ok": ok }));
    if ok {
        0
    } else {
        1
    }
}
