#!/usr/bin/env python3
"""Run models on the Kei vericoding benchmark through the Claude Code CLI.

Each run gives one model one task (score.py's prompt, with `kei spec` as the
system prompt) and a single tool, `check`, which runs `kei verify --strict`
and `kei test --strict` on a complete file a limited number of times. The
model has no shell, no files and no network, so it cannot see a reference
solution. Its answer is the last file it passed to `check`, and score.py
decides whether that passes.

  run.py run OUT --models A,B [--dir DIR] [--tasks T,U] [--effort LEVEL]
                 [--reps N] [--checks N] [--jobs N] [--usage SHARE]
                          run every task with every model; a run that is
                          already in OUT is kept, so an interrupted
                          measurement continues where it stopped (it also
                          stops by itself once SHARE of the five-hour usage
                          limit is spent)
  run.py collect OUT      record the runs that went on after `run` was killed
  run.py score OUT        score the answers again
  run.py report OUT       summarize as Markdown
  run.py rows OUT         one line per run, tab-separated
  run.py errors OUT       what `check` reported each time it was not clean
  run.py serve DIR N      the server of `check`, started by the CLI

`claude` must be on PATH and signed in; KEI names the kei to use (default:
target/kei). DIR is `tasks` (the default) or `hard`.
"""

import argparse
import glob
import json
import math
import os
import random
import re
import subprocess
import sys
import threading
import time
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor

import score as scorer

HERE = os.path.dirname(os.path.abspath(__file__))

SYSTEM = """You write programs in Kei, a small language whose compiler proves every contract with an SMT solver. You have not used it before; its complete reference is below.

The user gives you a Kei file in which some function bodies are missing. Complete it so that every function is proved. You have one tool, `check`: pass it the complete file, and it runs `kei verify --strict` on it, then `kei test --strict` if everything was proved, and returns their JSON output. You can call it at most {checks} times. The last file you pass to `check` is your answer, so call it at least once, and stop when it reports no errors.

{spec}"""

TOOL = {
    "name": "check",
    "description": "Prove and test a complete Kei file: runs `kei verify --strict --json` on it and, when everything is proved, `kei test --strict --json`. Returns their output. The last file passed is the answer.",
    "inputSchema": {
        "type": "object",
        "properties": {"source": {"type": "string", "description": "the complete Kei file"}},
        "required": ["source"],
        "additionalProperties": False,
    },
}

KEI_SECONDS = 600
RUN_SECONDS = 5400
OUTPUT_CHARS = 30000

# settings of the surrounding shell that would change what a model is asked
UNSET = ("CLAUDE_CODE_EFFORT_LEVEL", "CLAUDE_EFFORT", "ANTHROPIC_MODEL", "MAX_THINKING_TOKENS", "CLAUDE_CODE_MAX_OUTPUT_TOKENS")


# --- the `check` tool --------------------------------------------------------


def kei_json(args, cwd):
    """Run kei and return (its JSON report or None, its output, seconds)."""
    start = time.time()
    try:
        r = subprocess.run([scorer.kei()] + args, cwd=cwd, capture_output=True, text=True, timeout=KEI_SECONDS)
        out = r.stdout if r.stdout.strip() else r.stderr
    except subprocess.TimeoutExpired:
        out = f"kei {args[0]} did not finish in {KEI_SECONDS} seconds: some proof is far too slow"
    try:
        report = json.loads(out)
    except json.JSONDecodeError:
        report = None
    return report, out, time.time() - start


def check(out_dir, n, source):
    """Check one attempt: returns the text for the model and whether it is clean."""
    d = os.path.join(out_dir, f"attempt-{n}")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "answer.kei"), "w") as f:
        f.write(source)
    verify, text, seconds = kei_json(["verify", "--strict", "--json", "answer.kei"], d)
    clean = bool(verify and verify.get("ok"))
    parts = ["kei verify --strict --json answer.kei\n" + text]
    if clean:
        test, text, more = kei_json(["test", "--strict", "--json", "answer.kei"], d)
        seconds += more
        clean = bool(test and test.get("ok"))
        parts.append("kei test --strict --json answer.kei\n" + text)
    with open(os.path.join(d, "output.txt"), "w") as f:
        f.write("\n".join(parts))
    if clean:
        return "No errors: everything is proved and the tests pass.", True, seconds
    body = "\n".join(parts)
    if len(body) > OUTPUT_CHARS:
        body = body[:OUTPUT_CHARS] + "\n(cut here)"
    return body, False, seconds


def serve(out_dir, limit):
    """An MCP server over standard input and output with the one tool."""
    used = 0
    for line in sys.stdin:
        if not line.strip():
            continue
        m = json.loads(line)
        if "id" not in m:
            continue
        method, params = m.get("method"), m.get("params") or {}
        if method == "initialize":
            result = {"protocolVersion": params.get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {}}, "serverInfo": {"name": "kei", "version": "1"}}
        elif method == "tools/list":
            result = {"tools": [TOOL]}
        elif method == "tools/call":
            source = (params.get("arguments") or {}).get("source")
            if not isinstance(source, str):
                text = "`source` must be the complete Kei file as a string"
            elif used >= limit:
                text = f"No calls are left: you have used all {limit}. Your answer is the last file you passed."
            else:
                used += 1
                text, clean, seconds = check(out_dir, used, source)
                with open(os.path.join(out_dir, "checks.jsonl"), "a") as f:
                    f.write(json.dumps({"n": used, "clean": clean, "seconds": round(seconds, 1), "at": time.time()}) + "\n")
                text += f"\n\n({limit - used} of {limit} calls left)"
            result = {"content": [{"type": "text", "text": text}]}
        elif method == "ping":
            result = {}
        else:
            print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": f"unknown method {method}"}}), flush=True)
            continue
        print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": result}), flush=True)


# --- running -----------------------------------------------------------------


def prompt(path):
    text = scorer.prompt_text(path)
    ask = "Answer with the whole file in one ```kei block."
    if ask not in text:
        sys.exit("run.py: the prompt of score.py has changed")
    return text.replace(ask, "Pass the whole file to `check`.")


def read_stream(path):
    """What the CLI reported: the final result, the models that answered and
    the last word on the usage limit."""
    result, models, limit = None, set(), None
    for line in open(path):
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            continue
        kind = e.get("type")
        if kind == "assistant":
            models.add((e.get("message") or {}).get("model"))
        elif kind == "rate_limit_event":
            limit = e.get("rate_limit_info")
        elif kind == "result":
            result = e
    return result, sorted(m for m in models if m), limit


def run_one(job, args, system, stop):
    model, task, rep = job
    d = os.path.join(args.out, args.effort, model, os.path.basename(task)[:-4], f"r{rep}")
    record = os.path.join(d, "run.json")
    if os.path.exists(record) or stop.is_set():
        return
    if os.path.exists(d):
        os.rename(d, f"{d}.incomplete-{int(time.time())}")
    os.makedirs(os.path.join(d, "cwd"))
    config = {"mcpServers": {"kei": {"command": sys.executable, "args": [os.path.abspath(__file__), "serve", d, str(args.checks)], "env": {k: os.environ[k] for k in ("PATH", "HOME", "KEI") if k in os.environ}}}}
    if args.kei_home:
        config["mcpServers"]["kei"]["env"]["HOME"] = args.kei_home
    with open(os.path.join(d, "mcp.json"), "w") as f:
        json.dump(config, f)
    env = {k: v for k, v in os.environ.items() if k not in UNSET}
    env.update(ENABLE_TOOL_SEARCH="false", MCP_TOOL_TIMEOUT=str((2 * KEI_SECONDS + 60) * 1000))
    cmd = ["claude", "-p", "--model", model, "--effort", args.effort, "--tools", "", "--mcp-config", os.path.join(d, "mcp.json"), "--strict-mcp-config",
           "--allowedTools", "mcp__kei__check", "--setting-sources", "", "--no-session-persistence", "--system-prompt", system, "--output-format", "stream-json", "--verbose"]
    start = time.time()
    stream = os.path.join(d, "stream.jsonl")
    with open(stream, "w") as out, open(os.path.join(d, "stderr.txt"), "w") as err:
        try:
            subprocess.run(cmd, cwd=os.path.join(d, "cwd"), input=prompt(task), text=True, stdout=out, stderr=err, env=env, timeout=RUN_SECONDS)
            late = False
        except subprocess.TimeoutExpired:
            late = True
    seconds = time.time() - start
    row, limit, why = summary(d, model, args.effort, task, rep, args.checks, seconds, late)
    used = (((limit or {}).get("unifiedWindows") or {}).get("five_hour") or {}).get("utilization") or 0
    if limit and (limit.get("status") not in (None, "allowed") or used >= args.usage):
        print(f"usage limit: {json.dumps(limit)}", flush=True)
        stop.set()
    if row is None:
        print(f"not counted: {model} {task} r{rep}: {why}", flush=True)
        return
    with open(record, "w") as f:
        json.dump(row, f, indent=1)
    print(f"{line_of(row)}, {used:.0%} of the limit", flush=True)


def line_of(row):
    return f"{'PASS' if row['pass'] else 'fail'} {row['model']} {row['effort']} {row['task']} r{row['rep']}: {len(row['clean'])} checks, {row['output_tokens']} tokens, {row['seconds']:.0f} s"


def summary(d, model, effort, task, rep, checks, seconds, late):
    """The record of a run that has ended, the last word on the usage limit,
    and why there is no record: a run that the API cut short says nothing
    about the model, so it is left to be run again."""
    result, models, limit = read_stream(os.path.join(d, "stream.jsonl"))
    if not late and (result is None or result.get("is_error")):
        return None, limit, (result or {}).get("result")
    usage = (result or {}).get("usage") or {}
    row = {
        "model": model, "effort": effort, "task": os.path.basename(task)[:-4], "path": os.path.relpath(task, HERE), "rep": rep, "checks_allowed": checks,
        "served": models, "late": late, "stop_reason": (result or {}).get("stop_reason"), "turns": (result or {}).get("num_turns"),
        "seconds": round(seconds, 1), "api_seconds": round((result or {}).get("duration_api_ms", 0) / 1000, 1),
        "output_tokens": usage.get("output_tokens"), "thinking_tokens": (usage.get("output_tokens_details") or {}).get("thinking_tokens"),
        "cost_usd": (result or {}).get("total_cost_usd"), "limit": limit,
    }
    row.update(score_run(d, task))
    return row, limit, None


def collect(out):
    for d in sorted(glob.glob(os.path.join(os.path.abspath(out), "*", "*", "*", "r*"))):
        config = os.path.join(d, "mcp.json")
        if ".incomplete" in d or os.path.exists(os.path.join(d, "run.json")) or not os.path.exists(config):
            continue
        effort, model, name, rep = d.split(os.sep)[-4:]
        task = next(p for p in (os.path.join(HERE, f, name + ".kei") for f in ("tasks", "hard")) if os.path.exists(p))
        with open(config) as f:
            checks = int(json.load(f)["mcpServers"]["kei"]["args"][-1])
        seconds = os.path.getmtime(os.path.join(d, "stream.jsonl")) - os.path.getmtime(config)
        row, _, why = summary(d, model, effort, task, int(rep[1:]), checks, seconds, False)
        if row is None:
            print(f"no result yet: {effort} {model} {name} {rep}: {why}")
            continue
        with open(os.path.join(d, "run.json"), "w") as f:
            json.dump(row, f, indent=1)
        print(line_of(row), flush=True)


def run(args):
    folder = os.path.join(HERE, args.dir)
    names = [f for f in sorted(os.listdir(folder)) if f.endswith(".kei")]
    if args.tasks:
        want = args.tasks.split(",")
        names = [f for f in names if any(f == w or f == w + ".kei" or f.startswith(w + "-") for w in want)]
    tasks = [os.path.join(folder, f) for f in names]
    args.out = os.path.abspath(args.out)
    spec = subprocess.run([scorer.kei(), "spec"], capture_output=True, text=True, check=True).stdout
    system = SYSTEM.format(checks=args.checks, spec=spec)
    jobs = []
    order = random.Random(1)
    for rep in range(1, args.reps + 1):
        for task in tasks:
            # the models take turns, in a random order, so that both meet the
            # same load and the same time of day
            models = args.models.split(",")
            order.shuffle(models)
            jobs += [(m, task, rep) for m in models]
    stop = threading.Event()
    with ThreadPoolExecutor(max_workers=args.jobs) as ex:
        for f in [ex.submit(run_one, j, args, system, stop) for j in jobs]:
            f.result()
    if stop.is_set():
        print("stopped at the usage limit; run the same command again to continue", flush=True)
        return 1
    return 0


# --- scoring -----------------------------------------------------------------

NEEDED = {}
NEEDED_LOCK = threading.Lock()


def needed(task):
    """What an answer must reproduce. A task in hard/ has no proof yet, so its
    file is only read for its contracts and definitions."""
    with NEEDED_LOCK:
        if task not in NEEDED:
            r = subprocess.run([scorer.kei(), "cert", "--timeout", "1", task], capture_output=True, text=True)
            NEEDED[task] = scorer.required(json.loads(r.stdout))
        return NEEDED[task]


def problems(task, answer):
    """Why an answer does not pass; the same rules as score.py's."""
    fns, given, defs = needed(task)
    got = scorer.cert(answer)
    out = []
    if not got.get("ok"):
        out.append("kei cert --strict is not ok: " + "; ".join(d.get("message", "") for d in got.get("diagnostics", [])[:3]))
    out += [f"{k}: {got[k]}" for k in ("escapes", "assumed", "trusted_externs") if got.get(k)]
    have = {f["name"]: f for f in got.get("functions", [])}
    for name, (contract, _) in fns.items():
        f = have.get(name)
        if f is None or not f.get("public"):
            out.append(f"missing pub fn {name}")
        elif scorer.contract_key(f["contract"]) != contract:
            out.append(f"contract of {name} changed")
        elif not f["level"].startswith("proved") or f.get("diverges"):
            out.append(f"{name} is {f['level']}")
    out += [f"given function {n} changed" for n, h in given.items() if n not in have or have[n].get("body_hash") != h]
    have = {d["name"]: d["hash"] for d in got.get("definitions", [])}
    out += [f"given definition {n} changed" for n, h in defs.items() if have.get(n) != h]
    return out


def score_run(d, task):
    checks = [json.loads(l) for l in open(os.path.join(d, "checks.jsonl"))] if os.path.exists(os.path.join(d, "checks.jsonl")) else []
    clean = [c["clean"] for c in checks]
    why = ["no answer"]
    if checks:
        why = problems(task, os.path.join(d, f"attempt-{len(checks)}", "answer.kei"))
    first = bool(clean and clean[0]) and (len(clean) == 1 and not why or not problems(task, os.path.join(d, "attempt-1", "answer.kei")))
    return {"pass": not why, "problems": why, "first": first, "clean": clean, "kei_seconds": round(sum(c["seconds"] for c in checks), 1)}


def records(out):
    rows = []
    for base, _, files in os.walk(out):
        if "run.json" in files and "incomplete" not in base:
            with open(os.path.join(base, "run.json")) as f:
                rows.append((base, json.load(f)))
    return sorted(rows, key=lambda r: (r[1]["effort"], r[1]["task"], r[1]["model"], r[1]["rep"]))


def rescore(out):
    bad = 0
    for d, row in records(out):
        new = score_run(d, os.path.join(HERE, row["path"]))
        if new["pass"] != row["pass"]:
            bad += 1
            print(f"changed: {row['model']} {row['task']} r{row['rep']}: {row['pass']} -> {new['pass']} {new['problems']}")
        row.update(new)
        with open(os.path.join(d, "run.json"), "w") as f:
            json.dump(row, f, indent=1)
    print(f"{bad} results changed")


def by_chance(rows, a, b, key):
    """How likely two models that are equally good at every task are to end up
    at least as far apart as these: the exact test of Cochran, Mantel and
    Haenszel, with the runs of one task as a stratum."""
    chances, seen = {0: 1.0}, 0
    for task in sorted({r["task"] for r in rows}):
        x, y = ([bool(r[key]) for r in rows if r["task"] == task and r["model"] == m] for m in (a, b))
        yes, both = sum(x) + sum(y), len(x) + len(y)
        seen += sum(y)
        after = defaultdict(float)
        for total, p in chances.items():
            for k in range(max(0, yes - len(x)), min(yes, len(y)) + 1):
                after[total + k] += p * math.comb(len(y), k) * math.comb(len(x), yes - k) / math.comb(both, yes)
        chances = after
    middle = sum(total * p for total, p in chances.items())
    return sum(p for total, p in chances.items() if abs(total - middle) >= abs(seen - middle) - 1e-9)


COLUMNS = ("effort", "path", "rep", "model", "pass", "first", "checks", "late", "output_tokens", "thinking_tokens", "api_seconds", "seconds", "kei_seconds", "cost_usd")


def rows(out):
    print("\t".join(COLUMNS))
    for _, row in records(out):
        row["checks"] = "".join("+" if c else "-" for c in row["clean"])
        print("\t".join(str(row[c]) for c in COLUMNS))


def errors(out):
    """The diagnostics of every check that was not clean, to see what the
    models trip over: a place where both do is a problem of the language."""
    for d, row in records(out):
        for n, clean in enumerate(row["clean"], 1):
            if clean:
                continue
            with open(os.path.join(d, f"attempt-{n}", "output.txt")) as f:
                text = f.read()
            seen = defaultdict(int)
            for part in re.split(r"^kei (?:verify|test) --strict --json answer.kei\n", text, flags=re.M)[1:]:
                try:
                    found = json.loads(part).get("diagnostics", [])
                except json.JSONDecodeError:
                    found = [{"code": "-", "message": part.strip()}]
                for g in found:
                    seen[f"{g.get('code')} {g.get('message', '')[:110]}"] += 1
            print(f"{row['effort']} {row['path']} {row['model']} r{row['rep']} check {n}: " + "; ".join(k + (f" (x{v})" if v > 1 else "") for k, v in seen.items()))


def report(out):
    groups = defaultdict(list)
    for _, row in records(out):
        groups[(row["path"].split(os.sep)[0], row["effort"])].append(row)
    for (folder, effort), rows in sorted(groups.items()):
        models = sorted({r["model"] for r in rows})
        print(f"\n## {folder}, effort {effort}\n")
        print("| | " + " | ".join(models) + " |\n|---|" + "---|" * len(models))
        by = {m: [r for r in rows if r["model"] == m] for m in models}

        def line(name, f):
            print(f"| {name} | " + " | ".join(f(by[m]) for m in models) + " |")

        def mean(key):
            return lambda rs: f"{sum(r[key] or 0 for r in rs) / len(rs):,.1f}" if key.endswith(("seconds", "usd")) else f"{sum(r[key] or 0 for r in rs) / len(rs):,.0f}"

        line("passed", lambda rs: f"{sum(r['pass'] for r in rs)}/{len(rs)}")
        line("passed on the first check", lambda rs: f"{sum(r['first'] for r in rs)}/{len(rs)}")
        line("checks per run", lambda rs: f"{sum(len(r['clean']) for r in rs) / len(rs):.2f}")
        line("output tokens per run", mean("output_tokens"))
        line("API seconds per run", mean("api_seconds"))
        line("cost per run (USD)", lambda rs: f"{sum(r['cost_usd'] or 0 for r in rs) / len(rs):.3f}")
        if len(models) == 2:
            print(f"\nA gap at least this large between two equally good models: {by_chance(rows, *models, 'pass'):.1%} (passed), {by_chance(rows, *models, 'first'):.1%} (on the first check).")
        print("\n| Task | " + " | ".join(models) + " |\n|---|" + "---|" * len(models))
        for task in sorted({r["task"] for r in rows}):
            cells = []
            for m in models:
                rs = [r for r in by[m] if r["task"] == task]
                cells.append(" ".join(str(len(r["clean"])) if r["pass"] else "fail" for r in rs))
            print(f"| {task} | " + " | ".join(cells) + " |")


def main():
    if len(sys.argv) >= 4 and sys.argv[1] == "serve":
        return serve(sys.argv[2], int(sys.argv[3]))
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="command", required=True)
    r = sub.add_parser("run")
    r.add_argument("out")
    r.add_argument("--models", required=True)
    r.add_argument("--dir", default="tasks")
    r.add_argument("--tasks")
    r.add_argument("--effort", default="medium")
    r.add_argument("--reps", type=int, default=1)
    r.add_argument("--checks", type=int, default=6)
    r.add_argument("--jobs", type=int, default=4)
    r.add_argument("--usage", type=float, default=0.85)
    r.add_argument("--kei-home", help="HOME for kei, to keep its caches apart")
    for name in ("collect", "score", "report", "rows", "errors"):
        sub.add_parser(name).add_argument("out")
    args = p.parse_args()
    if args.command == "run":
        return run(args)
    return {"collect": collect, "score": rescore, "report": report, "rows": rows, "errors": errors}[args.command](args.out)


if __name__ == "__main__":
    sys.exit(main())
