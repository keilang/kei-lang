//! `kei check-protocol` (roadmap V7, ADR 0039; actors V8, ADR 0040): build
//! the protocol explorer (`explore.rs`), run it on every protocol and every
//! actor, and turn its answers into diagnostics and certificate entries.

use crate::ast::*;
use crate::diag::{Diag, Span};
use serde_json::{json, Value};
use std::process::Command;

/// Default bound on the length of a trace, and on the number of states.
pub const DEFAULT_DEPTH: u64 = 10;
pub const DEFAULT_MAX_STATES: u64 = 1_000_000;
/// Default number and length of the random action sequences run on actors.
pub const DEFAULT_SEQUENCES: u64 = 10_000;
pub const DEFAULT_STEPS: u64 = 20;

/// How far to explore protocols and to test actors.
pub struct Bounds {
    pub depth: u64,
    pub max_states: u64,
    pub sequences: u64,
    pub steps: u64,
    pub seed: u64,
}

/// What stateful testing found for one actor.
pub struct ActorOutcome {
    pub name: String,
    pub protocol: String,
    pub span: Span,
    /// where each action of the actor is written
    pub actions: Vec<(String, Span)>,
    pub run: Value,
}

/// The outcomes of every protocol and every actor of a program.
#[derive(Default)]
pub struct Report {
    pub protocols: Vec<Outcome>,
    pub actors: Vec<ActorOutcome>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.protocols.is_empty() && self.actors.is_empty()
    }
}

/// What the explorer found for one protocol.
pub struct Outcome {
    pub name: String,
    pub span: Span,
    /// the explorer's JSON answer for the protocol as written
    pub run: Value,
    /// per action with guards: (action, whether some invariant or contract
    /// failed once the action ignored its guards)
    pub mutants: Vec<(String, bool)>,
    /// The induction proof of the invariants (ADR 0054): per step (`init`
    /// and each action), whether the prover showed that it establishes or
    /// keeps every invariant. All true means the invariants hold in every
    /// reachable state, whatever the depth explored.
    pub inductive: Vec<(String, bool)>,
}

impl Outcome {
    /// Every invariant is proved for every reachable state.
    pub fn proved(&self) -> bool {
        !self.inductive.is_empty() && self.inductive.iter().all(|(_, p)| *p)
    }
    /// How much the protocol's invariants are known to hold: `proved`
    /// (induction), `complete` (every reachable state explored), or
    /// `bounded` (only traces up to the depth explored).
    pub fn assurance(&self) -> &'static str {
        if self.proved() {
            "proved"
        } else if self.run["complete"] == true {
            "complete"
        } else {
            "bounded"
        }
    }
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

/// The C program of the explorer: `prog` in checked mode, the harness
/// printers and the explorer (`explore.rs`).
pub fn explorer_source(prog: &Program) -> Result<String, String> {
    let cprog = crate::c_program(&crate::codegen::erase_ghosts(prog));
    let mut cg = crate::codegen::Cg::new(&cprog, crate::codegen::Mode::Checked);
    cg.program();
    let mut c = cg.finish();
    c.push_str(crate::codegen::HARNESS_PRELUDE);
    c.push_str(&crate::codegen::harness_types(&cprog));
    c.push_str(&crate::explore::explorer(&cprog)?);
    Ok(c)
}

/// The explorer of the program at `path` (`prog`) by compiler/gen (roadmap
/// R6b, ADR 0070), or by src/codegen.rs with KEI_RUST_CODEGEN=1, under
/// stage0, and when compiler/gen fails where src/codegen.rs does not.
fn explorer_c(path: Option<&str>, prog: &Program) -> Result<String, String> {
    let Some(path) = path.filter(|_| !crate::front::rust_codegen()) else { return explorer_source(prog) };
    match crate::front::kei_explorer(path) {
        Ok(c) if !c.is_empty() => Ok(c),
        kei => {
            let c = explorer_source(prog)?;
            let why = kei.err().unwrap_or_else(|| "no C".into());
            eprintln!("note: compiler/gen failed on the protocol explorer ({why}); using the Rust code generator");
            Ok(c)
        }
    }
}

/// Explore every protocol of `prog` to `b.depth` actions, and test every
/// actor with `b.sequences` random sequences. With `mutants`, also run each
/// action without its guards (only for a protocol that holds).
/// With `path`, the program's source, compiler/gen writes the explorer
/// (roadmap R6b); without, src/codegen.rs from the program as given.
pub fn run(path: Option<&str>, prog: &Program, b: &Bounds, mutants: bool) -> Result<Report, String> {
    if prog.protocols.is_empty() {
        return Ok(Report::default());
    }
    let (depth, max_states) = (b.depth, b.max_states);
    let c = explorer_c(path, prog)?;
    let dir = crate::work_dir();
    let c_path = dir.join("explore.c");
    let exe = dir.join("explore");
    std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
    crate::compile_c(&c_path, &exe, None, None, "-O1")?;
    let call = |args: Vec<String>| -> Result<Value, String> {
        let out = Command::new(&exe).args(args).output().map_err(|e| e.to_string())?;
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
        let explore = |mutant: i64| vec![pi.to_string(), depth.to_string(), mutant.to_string(), max_states.to_string()];
        let r = call(explore(-1))?;
        let mut ms = vec![];
        if mutants && r["status"] == "ok" {
            for (ai, a) in pr.actions.iter().enumerate() {
                let guarded = prog.find_fn(&a.func).is_some_and(|f| f.requires.len() > a.generated_requires(pr.invariants.len()));
                if guarded {
                    let m = call(explore(ai as i64))?;
                    ms.push((a.label.clone(), m["status"] != "ok"));
                }
            }
        }
        let inductive = if r["status"] == "ok" { induction(prog, pr) } else { vec![] };
        res.push(Outcome { name: pr.name.clone(), span: pr.span, run: r, mutants: ms, inductive });
    }
    let mut actors = vec![];
    for (ai, a) in prog.actors.iter().enumerate() {
        let r = call(vec!["actor".into(), ai.to_string(), b.sequences.to_string(), b.steps.to_string(), b.seed.to_string()])?;
        let actions = a.actions.iter().map(|h| (h.label.clone(), prog.find_fn(&h.func).map(|f| f.span).unwrap_or(a.span))).collect();
        actors.push(ActorOutcome { name: a.name.clone(), protocol: a.protocol.clone(), span: a.span, actions, run: r });
    }
    Ok(Report { protocols: res, actors })
}

/// Time for each induction step: one ordinary proof of an action.
const INDUCTION_TIMEOUT: u64 = 10_000;

/// Assurance ranks of a protocol, strongest first (for `kei cert --diff`).
pub fn assurance_rank(a: &str) -> u8 {
    match a {
        "proved" => 3,
        "complete" => 2,
        "bounded" => 1,
        _ => 0,
    }
}

/// Try to prove the invariants of `pr` by induction (ADR 0054): `P@init`
/// establishes each of them, and each action `P@a`, which already assumes
/// them and its guards on entry, keeps each of them. The proof copies the
/// generated functions with the invariants added to their `ensures`; the
/// functions themselves stay as they are.
fn induction(prog: &Program, pr: &Protocol) -> Vec<(String, bool)> {
    let Some(st) = prog.find_struct(&pr.state) else { return vec![] };
    let span = pr.span;
    let ex = |kind: ExprKind| Expr { kind, span };
    let fields: Vec<String> = st.fields.iter().map(|(f, _)| f.clone()).collect();
    let inv_calls = |args: &dyn Fn(&str) -> Expr| -> Vec<Expr> {
        pr.invariants.iter().map(|i| ex(ExprKind::Call(i.func.clone(), fields.iter().map(|f| args(f)).collect()))).collect()
    };
    let mut jobs: Vec<(FnDecl, crate::verify::Probe)> = vec![];
    let mut labels = vec![];
    if let Some(init) = prog.find_fn(&pr.init) {
        let mut f = init.clone();
        f.ensures.extend(inv_calls(&|x| ex(ExprKind::Field(Box::new(ex(ExprKind::Var("result".into()))), x.to_string()))));
        jobs.push((f, crate::verify::Probe::None));
        labels.push("init".to_string());
    }
    for a in &pr.actions {
        let Some(af) = prog.find_fn(&a.func) else { continue };
        let mut f = af.clone();
        // the state variables are the action's first (inout) parameters
        let names: Vec<String> = f.params.iter().take(fields.len()).map(|p| p.name.clone()).collect();
        f.ensures.extend(inv_calls(&|x| {
            let i = fields.iter().position(|g| g == x).unwrap_or(0);
            ex(ExprKind::Var(names.get(i).cloned().unwrap_or_default()))
        }));
        jobs.push((f, crate::verify::Probe::None));
        labels.push(a.label.clone());
    }
    let rs = crate::verify::run_probes(prog, &jobs, INDUCTION_TIMEOUT);
    labels.into_iter().zip(rs).map(|(l, r)| (l, !r.solver_error && r.status == crate::verify::Status::Proved)).collect()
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

/// The last step of an actor's trace: where the view and the protocol's
/// state part.
fn render_split(trace: &[Value]) -> String {
    let Some(last) = trace.last() else { return String::new() };
    let (Some(s), Some(v)) = (last["state"].as_object(), last["view"].as_object()) else { return String::new() };
    let diff: Vec<String> = s
        .iter()
        .filter(|(k, x)| v.get(*k) != Some(*x))
        .map(|(k, x)| {
            format!("\n       `{k}`: the protocol has {}, the actor's view {}", plain(x), v.get(k).map(plain).unwrap_or_default())
        })
        .collect();
    diff.concat()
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

/// Errors for violations, actions never taken and actors that part from
/// their protocol; warnings for guards that no invariant needs.
pub fn diags(rep: &Report, b: &Bounds) -> Vec<Diag> {
    let depth = b.depth;
    let mut out = vec![];
    // invariants that hold where explored but are not proved by induction
    // (ADR 0054): known only up to the depth, unless every state was reached
    for r in rep.protocols.iter().filter(|r| !r.violated() && r.untaken().is_empty() && !r.proved()) {
        let open: Vec<String> = r.inductive.iter().filter(|(_, p)| !*p).map(|(l, _)| format!("`{l}`")).collect();
        let reach = if r.run["complete"] == true {
            "every reachable state was explored, so they hold".to_string()
        } else {
            format!("they are known to hold only for traces of up to {depth} actions")
        };
        let mut d = Diag::error("K0240", r.span, format!("protocol `{}`: the invariants are not proved by induction; {reach}", r.name));
        d.severity = "warning";
        out.push(
            d.with_hint(
                format!(
                    "not proved to keep them: {}. Strengthen the invariants until every step keeps them; the actions, and actors that implement the protocol, are proved assuming them",
                    open.join(", ")
                ),
            ),
        );
    }
    for r in &rep.actors {
        let v = &r.run;
        if v["status"] == "ok" {
            // an action that never ran was not tested
            for (a, n) in v["actions"].as_object().into_iter().flatten() {
                if n.as_u64() == Some(0) {
                    let span = r.actions.iter().find(|(l, _)| l == a).map(|x| x.1).unwrap_or(r.span);
                    out.push(
                        Diag::error(
                            "K0233",
                            span,
                            format!("actor `{}`: action `{a}` never ran in {} random sequences, so it was not tested", r.name, v["sequences"]),
                        )
                        .with_hint("the protocol rarely or never allows it within the sequence length: raise --steps or --sequences, or check the protocol's guards"),
                    );
                }
            }
            continue;
        }
        let name = v["name"].as_str().unwrap_or("");
        let msg = crate::names::kei_ident(v["message"].as_str().unwrap_or(""));
        let trace = v["trace"].as_array().cloned().unwrap_or_default();
        let steps = trace.len().saturating_sub(1);
        let what = match v["kind"].as_str().unwrap_or("") {
            "view" => format!("after {steps} action(s), ending with `{name}`, its view is not the state of `{}`", r.protocol),
            "action" => format!("its action `{name}` fails after {} earlier action(s): {msg}", steps.saturating_sub(1)),
            "protocol" => format!("the protocol's action `{name}` fails: {msg}"),
            "init" => format!("its initial state cannot be built: {msg}"),
            "view_failed" if steps == 0 => "the view (`refines`) of its initial state cannot be computed".to_string(),
            "view_failed" => format!("after {steps} action(s), ending with `{name}`, its view (`refines`) cannot be computed"),
            _ => format!("its initial view is not the initial state of `{}`", r.protocol),
        };
        let span = r.actions.iter().find(|(l, _)| l == name).map(|x| x.1).unwrap_or(r.span);
        out.push(
            Diag::error(
                "K0236",
                span,
                format!(
                    "actor `{}` (seed {}): {what}; the shortest trace found:{}{}",
                    r.name,
                    v["seed"],
                    render_trace(&trace),
                    render_split(&trace)
                ),
            )
            .with_hint("each line is an action and the protocol's state variables it changed; fix the actor's action or its `refines`"),
        );
    }
    for r in &rep.protocols {
        let v = &r.run;
        if r.violated() {
            let steps = v["trace"].as_array().map(|t| t.len().saturating_sub(1)).unwrap_or(0);
            let name = v["name"].as_str().unwrap_or("");
            let what = match v["kind"].as_str().unwrap_or("") {
                "invariant" => format!("invariant `{name}` is violated after {steps} action(s)"),
                "init" => format!("the initial state cannot be built: {}", crate::names::kei_ident(v["message"].as_str().unwrap_or(""))),
                _ => format!(
                    "action `{name}` fails after {steps} earlier action(s): {}",
                    crate::names::kei_ident(v["message"].as_str().unwrap_or(""))
                ),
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

/// The certificate entry of each actor.
pub fn actor_summary(rep: &Report) -> Value {
    Value::Array(
        rep.actors
            .iter()
            .map(|r| {
                let v = &r.run;
                json!({
                    "name": r.name,
                    "implements": r.protocol,
                    "status": if v["status"] != "ok" {
                        "failed"
                    } else if v["actions"].as_object().is_some_and(|m| m.values().any(|n| n.as_u64() == Some(0))) {
                        "vacuous"
                    } else {
                        "tested"
                    },
                    "sequences": v["sequences"],
                    "steps": v["steps"],
                    "seed": v["seed"],
                    "actions": v["actions"],
                })
            })
            .collect(),
    )
}

/// The certificate entry of each protocol.
pub fn summary(rep: &Report, depth: u64) -> Value {
    Value::Array(
        rep.protocols
            .iter()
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
                    "assurance": r.assurance(),
                    "inductive": r.inductive.iter().map(|(l, p)| (l.clone(), json!(p))).collect::<serde_json::Map<String, Value>>(),
                })
            })
            .collect(),
    )
}

/// The summary lines of every protocol and actor, for the text output.
pub fn lines(rep: &Report, depth: u64) -> Vec<String> {
    let mut out: Vec<String> = rep.protocols.iter().map(|r| line(r, depth)).collect();
    for r in &rep.actors {
        let v = &r.run;
        let untested = v["actions"].as_object().is_some_and(|m| m.values().any(|n| n.as_u64() == Some(0)));
        out.push(if v["status"] == "ok" && !untested {
            format!(
                "  ok      actor `{}` implements `{}`: {} random sequences ({} actions) agree with the protocol",
                r.name, r.protocol, v["sequences"], v["steps"]
            )
        } else {
            format!("  FAIL    actor `{}` implements `{}`", r.name, r.protocol)
        });
    }
    out
}

/// The summary line of one protocol, for the text output.
fn line(r: &Outcome, depth: u64) -> String {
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
    if r.proved() {
        return format!(
            "  ok      protocol `{}`: invariants proved for every reachable state (by induction); explored {reach}; guard mutants caught {caught}/{}",
            r.name,
            r.mutants.len()
        );
    }
    format!("  ok      protocol `{}`: invariants hold in {reach}; guard mutants caught {caught}/{}", r.name, r.mutants.len())
}

/// `kei check-protocol [path] [--depth N] [--max-states N] [--sequences N]
/// [--steps N] [--seed N] [--json]`.
pub fn cmd(path: &str, prog: &Program, files: &[String], b: &Bounds, json_out: bool) -> i32 {
    let rep = match run(Some(path), prog, b, true) {
        Ok(r) => r,
        Err(e) => {
            let mut d = [Diag::error("K0501", Default::default(), e)];
            crate::emit(&mut d, files, json_out, json!({}));
            return 1;
        }
    };
    let mut ds = diags(&rep, b);
    let ok = !ds.iter().any(|d| d.severity == "error");
    if !json_out {
        if rep.is_empty() {
            println!("no protocol");
        }
        for l in lines(&rep, b.depth) {
            println!("{l}");
        }
    }
    crate::emit(&mut ds, files, json_out, json!({ "protocols": summary(&rep, b.depth), "actors": actor_summary(&rep), "ok": ok }));
    if ok {
        0
    } else {
        1
    }
}
