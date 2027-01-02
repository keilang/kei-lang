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
                 [--languages kei,go,rust]
                          run every task with every model; a run that is
                          already in OUT is kept, so an interrupted
                          measurement continues where it stopped (it also
                          stops by itself once SHARE of the five-hour usage
                          limit is spent)
  run.py collect OUT      record the runs that went on after `run` was killed
  run.py score OUT        score the answers again
  run.py report OUT       summarize as Markdown
  run.py rows OUT         one line per run, tab-separated
  run.py history          the table of results/README.md, from every .tsv file
                          that `rows` wrote in results/ (--write puts it there)
  run.py errors OUT       what `check` reported each time it was not clean
  run.py serve DIR N [TASK LANGUAGE]
                          the server of `check`, started by the CLI

`claude` must be on PATH and signed in; KEI names the kei to use (default:
target/kei). DIR is `tasks` (the default), `hard`, `upkeep` or `apps`. The
tasks in `apps` are whole programs: `check` builds one and runs the tests that
the model may see (apps.py), and --languages gives them in Go and Rust too.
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

import apps
import score as scorer

HERE = os.path.dirname(os.path.abspath(__file__))

SYSTEM = """You write programs in Kei, a small language whose compiler proves every contract with an SMT solver. You have not used it before; its complete reference is below.

{work} You have one tool, `check`: pass it the complete file, and it runs `kei verify --strict` on it, then `kei test --strict` if everything was proved, and returns their JSON output. You can call it at most {checks} times. The last file you pass to `check` is your answer, so call it at least once, and stop when it reports no errors.

{spec}"""

WRITE = "The user gives you a Kei file in which some function bodies are missing. Complete it so that every function is proved."
CHANGE = "The user gives you a Kei file that works and asks for a change. Make the change so that every function is still proved."

APP = """You write programs in {language}.{spec_below} The user describes a program. {tools} You can call `check` at most {checks} times. The last file you pass to `check` is your answer, so call it at least once. It is tested further afterwards, on everything that the description says, so think about what `check` does not try.{spec}"""

CHECK_APP = "You have one tool, `check`: pass it the complete source file, and it builds the program and runs a few tests."
CHECK_KEI_APP = "You have two tools. `check`: pass it the complete source file, and it proves and builds the program and runs a few tests. `doc`: it shows the functions of a package of the standard library with their contracts, as often as you like."

DOC = {
    "name": "doc",
    "description": "Show every declaration of a standard library package with its contract and its comment, as `kei doc` does.",
    "inputSchema": {
        "type": "object",
        "properties": {"package": {"type": "string", "description": "such as `std/net`"}},
        "required": ["package"],
        "additionalProperties": False,
    },
}

APP_TOOL = {
    "name": "check",
    "description": "Build a program from its complete source file and run a few tests on it. Returns what went wrong. The last file passed is the answer.",
    "inputSchema": {
        "type": "object",
        "properties": {"source": {"type": "string", "description": "the complete source file"}},
        "required": ["source"],
        "additionalProperties": False,
    },
}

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
    done = scorer.run_kei(args, cwd, KEI_SECONDS)
    if done is None:
        out = f"kei {args[0]} did not finish in {KEI_SECONDS} seconds: some proof is far too slow"
    else:
        out = done[0] if done[0].strip() else done[1]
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
        # a function whose tests never end, or can judge no input, has not been
        # tested, though none failed
        idle = [r for r in (test or {}).get("results", []) if r.get("status") == "timeout" or r.get("status") == "gave_up" and not r.get("tests") and r.get("unchecked")]
        clean = bool(test and test.get("ok")) and not idle
        parts.append("kei test --strict --json answer.kei\n" + text)
    with open(os.path.join(d, "output.txt"), "w") as f:
        f.write("\n".join(parts))
    if clean:
        warnings = verify.get("diagnostics")
        return "No errors: everything is proved and the tests pass." + (" Warnings:\n" + json.dumps(warnings, ensure_ascii=False, indent=1) if warnings else ""), True, seconds
    body = "\n".join(parts)
    if len(body) > OUTPUT_CHARS:
        body = body[:OUTPUT_CHARS] + "\n(cut here)"
    return body, False, seconds


def check_app(out_dir, n, source, task, language):
    """The same for a whole program."""
    d = os.path.join(out_dir, f"attempt-{n}")
    os.makedirs(d, exist_ok=True)
    path = os.path.join(d, "answer" + apps.LANGUAGES[language])
    with open(path, "w") as f:
        f.write(source)
    start = time.time()
    text, clean = apps.check(task, path)
    with open(os.path.join(d, "output.txt"), "w") as f:
        f.write(text)
    if len(text) > OUTPUT_CHARS:
        text = text[:OUTPUT_CHARS] + "\n(cut here)"
    return text, clean, time.time() - start


def doc(package):
    if not isinstance(package, str) or not re.fullmatch(r"std/[a-z0-9]+", package):
        return "`package` must be a package of the standard library, such as `std/net`"
    done = scorer.run_kei(["doc", package], seconds=60)
    return (done[0] or done[1]) if done else "kei doc did not finish"


def serve(out_dir, limit, task=None, language="kei"):
    """An MCP server over standard input and output with the tools."""
    used = 0
    tools = [TOOL] if task is None else [APP_TOOL] + [DOC] * (language == "kei")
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
            result = {"tools": tools}
        elif method == "tools/call" and params.get("name") == "doc" and DOC in tools:
            result = {"content": [{"type": "text", "text": doc((params.get("arguments") or {}).get("package"))}]}
        elif method == "tools/call":
            source = (params.get("arguments") or {}).get("source")
            if not isinstance(source, str):
                text = "`source` must be the complete file as a string"
            elif used >= limit:
                text = f"No calls are left: you have used all {limit}. Your answer is the last file you passed."
            else:
                used += 1
                text, clean, seconds = check(out_dir, used, source) if task is None else check_app(out_dir, used, source, task, language)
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


def folder_name(task, language):
    """The folder of the runs of a task: `19-parse-nat`, or `01-bank.go`."""
    return os.path.basename(task) + "." + language if os.path.isdir(task) else os.path.basename(task)[:-4]


def system_prompt(folder, language, checks):
    if folder != "apps":
        return SYSTEM.format(work=CHANGE if folder == "upkeep" else WRITE, checks=checks, spec=scorer.kei_spec())
    if language == "kei":
        about = " Kei is a small language whose compiler proves every contract with an SMT solver. You have not used it before; its complete reference is below."
        return APP.format(language="Kei", spec_below=about, tools=CHECK_KEI_APP, checks=checks, spec="\n\n" + scorer.kei_spec())
    return APP.format(language=language.capitalize(), spec_below="", tools=CHECK_APP, checks=checks, spec="")


def prompt(path, language="kei"):
    if os.path.isdir(path):
        return apps.prompt_text(path, language) + "\nPass the whole file to `check`.\n"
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


def run_one(job, args, systems, stop):
    model, task, rep, language = job
    d = os.path.join(args.out, args.effort, model, folder_name(task, language), f"r{rep}")
    record = os.path.join(d, "run.json")
    if os.path.exists(record) or stop.is_set():
        return
    if os.path.exists(d):
        os.rename(d, f"{d}.incomplete-{int(time.time())}")
    os.makedirs(os.path.join(d, "cwd"))
    with open(os.path.join(d, "kei.txt"), "w") as f:
        f.write(args.version)
    config = {"mcpServers": {"kei": {"command": sys.executable, "args": [os.path.abspath(__file__), "serve", d, str(args.checks)] + ([task, language] if os.path.isdir(task) else []), "env": {k: os.environ[k] for k in ("PATH", "HOME", "KEI") if k in os.environ}}}}
    if args.kei_home:
        config["mcpServers"]["kei"]["env"]["HOME"] = args.kei_home
    with open(os.path.join(d, "mcp.json"), "w") as f:
        json.dump(config, f)
    env = {k: v for k, v in os.environ.items() if k not in UNSET}
    env.update(ENABLE_TOOL_SEARCH="false", MCP_TOOL_TIMEOUT=str((2 * KEI_SECONDS + 60) * 1000))
    cmd = ["claude", "-p", "--model", model, "--effort", args.effort, "--tools", "", "--mcp-config", os.path.join(d, "mcp.json"), "--strict-mcp-config",
           "--allowedTools", "mcp__kei__check,mcp__kei__doc" if os.path.isdir(task) else "mcp__kei__check", "--setting-sources", "", "--no-session-persistence", "--system-prompt", systems[language], "--output-format", "stream-json", "--verbose"]
    start = time.time()
    stream = os.path.join(d, "stream.jsonl")
    with open(stream, "w") as out, open(os.path.join(d, "stderr.txt"), "w") as err:
        try:
            subprocess.run(cmd, cwd=os.path.join(d, "cwd"), input=prompt(task, language), text=True, stdout=out, stderr=err, env=env, timeout=RUN_SECONDS)
            late = False
        except subprocess.TimeoutExpired:
            late = True
    seconds = time.time() - start
    row, limit, why = summary(d, model, args.effort, task, language, rep, args.checks, seconds, late)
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


def kei_version():
    """The kei that is measured: `v0.3.0`, or `v0.3.0+95a98ee` for one built in
    this checkout from a later commit."""
    kei = os.path.abspath(scorer.kei())
    version = "v" + subprocess.run([kei, "--version"], capture_output=True, text=True, check=True).stdout.split()[-1]

    def git(*args):
        return subprocess.run(["git", *args], cwd=scorer.ROOT, capture_output=True, text=True).stdout.split()

    if kei.startswith(os.path.join(scorer.ROOT, "target") + os.sep) and version not in git("tag", "--points-at", "HEAD"):
        version += "".join("+" + c for c in git("describe", "--always", "--dirty", "--exclude", "*"))
    return version


def measured_kei(d):
    path = os.path.join(d, "kei.txt")
    if not os.path.exists(path):
        return None
    with open(path) as f:
        return f.read()


def line_of(row):
    return f"{'PASS' if row['pass'] else 'fail'} {row['model']} {row['effort']} {row['task']} r{row['rep']}: {len(row['clean'])} checks, {row['output_tokens']} tokens, {row['seconds']:.0f} s"


def summary(d, model, effort, task, language, rep, checks, seconds, late):
    """The record of a run that has ended, the last word on the usage limit,
    and why there is no record: a run that the API cut short says nothing
    about the model, so it is left to be run again."""
    result, models, limit = read_stream(os.path.join(d, "stream.jsonl"))
    if not late and (result is None or result.get("is_error")):
        return None, limit, (result or {}).get("result")
    # a run stopped after RUN_SECONDS has no totals: they come with the result
    usage = (result or {}).get("usage") or {}
    api_ms = (result or {}).get("duration_api_ms")
    cost = (result or {}).get("total_cost_usd")
    row = {
        "kei": measured_kei(d), "model": model, "effort": effort, "task": folder_name(task, language), "language": language, "path": os.path.relpath(task, HERE), "rep": rep, "checks_allowed": checks,
        "served": models, "late": late, "stop_reason": (result or {}).get("stop_reason"), "turns": (result or {}).get("num_turns"),
        "seconds": round(seconds, 1), "api_seconds": None if api_ms is None else round(api_ms / 1000, 1),
        "output_tokens": usage.get("output_tokens"), "thinking_tokens": (usage.get("output_tokens_details") or {}).get("thinking_tokens"),
        "cost_usd": None if cost is None else round(cost, 4), "limit": limit,
    }
    row.update(score_run(d, task, language))
    return row, limit, None


def collect(out):
    for d in sorted(glob.glob(os.path.join(os.path.abspath(out), "*", "*", "*", "r*"))):
        config = os.path.join(d, "mcp.json")
        if ".incomplete" in d or os.path.exists(os.path.join(d, "run.json")) or not os.path.exists(config):
            continue
        effort, model, name, rep = d.split(os.sep)[-4:]
        with open(config) as f:
            checks, *app = json.load(f)["mcpServers"]["kei"]["args"][3:]
        task, language = app or (next(p for p in (os.path.join(HERE, f, name + ".kei") for f in ("tasks", "hard", "upkeep")) if os.path.exists(p)), "kei")
        seconds = os.path.getmtime(os.path.join(d, "stream.jsonl")) - os.path.getmtime(config)
        row, _, why = summary(d, model, effort, task, language, int(rep[1:]), int(checks), seconds, False)
        if row is None:
            print(f"no result yet: {effort} {model} {name} {rep}: {why}")
            continue
        with open(os.path.join(d, "run.json"), "w") as f:
            json.dump(row, f, indent=1)
        print(line_of(row), flush=True)


def run(args):
    folder = os.path.join(HERE, args.dir)
    languages = args.languages.split(",")
    if args.dir != "apps" and languages != ["kei"]:
        sys.exit("run.py: only the tasks in apps can be given in another language than Kei")
    names = apps.names() if args.dir == "apps" else [f for f in sorted(os.listdir(folder)) if f.endswith(".kei")]
    if args.tasks:
        want = args.tasks.split(",")
        names = [f for f in names if any(f == w or f == w + ".kei" or f.startswith(w + "-") for w in want)]
    tasks = [os.path.join(folder, f) for f in names]
    args.out = os.path.abspath(args.out)
    args.version = kei_version()
    systems = {l: system_prompt(args.dir, l, args.checks) for l in languages}
    jobs = []
    order = random.Random(1)
    for rep in range(1, args.reps + 1):
        for task in tasks:
            # the models take turns, in a random order, so that both meet the
            # same load and the same time of day
            models = args.models.split(",")
            order.shuffle(models)
            jobs += [(m, task, rep, l) for l in languages for m in models]
    stop = threading.Event()
    with ThreadPoolExecutor(max_workers=args.jobs) as ex:
        for f in [ex.submit(run_one, j, args, systems, stop) for j in jobs]:
            f.result()
    if stop.is_set():
        print("stopped at the usage limit; run the same command again to continue", flush=True)
        return 1
    return 0


# --- scoring -----------------------------------------------------------------


def score_run(d, task, language="kei"):
    def score(n):
        if os.path.isdir(task):
            return apps.score(task, os.path.join(d, f"attempt-{n}", "answer" + apps.LANGUAGES[language]))
        return scorer.score(task, os.path.join(d, f"attempt-{n}", "answer.kei"), seconds=KEI_SECONDS)

    checks = [json.loads(l) for l in open(os.path.join(d, "checks.jsonl"))] if os.path.exists(os.path.join(d, "checks.jsonl")) else []
    clean = [c["clean"] for c in checks]
    last = score(len(checks)) if checks else {"problems": ["no answer"]}
    why = last["problems"]
    first = bool(clean and clean[0]) and not (why if len(clean) == 1 else score(1)["problems"])
    row = {"pass": not why, "problems": why, "first": first, "clean": clean, "kei_seconds": round(sum(c["seconds"] for c in checks), 1)}
    # what only the tasks in upkeep/ and in apps/ have
    row.update({k: last[k] for k in ("weakened", "person", "person_reference", "tests") if k in last})
    return row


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
        new = score_run(d, os.path.join(HERE, row["path"]), language_of(row))
        if new["pass"] != row["pass"]:
            bad += 1
            print(f"changed: {row['model']} {row['task']} r{row['rep']}: {row['pass']} -> {new['pass']} {new['problems']}")
        row.update(new)
        with open(os.path.join(d, "run.json"), "w") as f:
            json.dump(row, f, indent=1)
    print(f"{bad} results changed")


def language_of(row):
    """The records from before there were apps do not say it."""
    return row.get("language") or "kei"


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


COLUMNS = ("kei", "effort", "path", "rep", "model", "pass", "first", "checks", "late", "output_tokens", "thinking_tokens", "api_seconds", "seconds", "kei_seconds", "cost_usd", "language")


def rows(out):
    print("\t".join(COLUMNS))
    for _, row in records(out):
        row["checks"] = "".join("+" if c else "-" for c in row["clean"])
        row["language"] = language_of(row)
        print("\t".join(str(row.get(c)) for c in COLUMNS))


RESULTS = os.path.join(HERE, "results")
HISTORY = ("<!-- history -->\n", "<!-- /history -->\n")


def language_order(language):
    return list(apps.LANGUAGES).index(language)


def history():
    """One line for each measurement, the oldest first. A task counts once
    however often it was repeated: three passes in four runs are 0.75."""
    lines = ["| kei | Measured | Model | Effort | Tasks | Passed | On the first check | Output tokens per task |", "|---|---|---|---|---|---|---|---|"]
    for name in sorted(f for f in os.listdir(RESULTS) if f.endswith(".tsv")):
        with open(os.path.join(RESULTS, name)) as f:
            head, *runs = [l.rstrip("\n").split("\t") for l in f]
        groups = defaultdict(lambda: defaultdict(list))
        for run in runs:
            row = dict(zip(head, run))
            folder, task = row["path"].split("/", 1)
            groups[(row["kei"], folder, language_of(row), row["effort"], row["model"])][task].append(row)
        folders = ("tasks", "hard", "upkeep", "apps")
        for (kei, folder, language, effort, model), tasks in sorted(groups.items(), key=lambda g: (g[0][0], folders.index(g[0][1]), language_order(g[0][2]), g[0][3] != "medium", g[0][3:])):

            def share(key):
                passed = sum(sum(r[key] == "True" for r in rs) / len(rs) for rs in tasks.values())
                return f"{passed:.2f}".rstrip("0").rstrip(".") + f"/{len(tasks)} ({passed / len(tasks):.0%})"

            tokens = [[int(r["output_tokens"]) for r in rs if r["output_tokens"] != "None"] for rs in tasks.values()]
            means = [sum(t) / len(t) for t in tokens if t]
            lines.append(f"| {kei} | [{name[:10]}]({name}) | {model} | {effort} | `{folder}/`{"" if language == "kei" else " in " + language.capitalize()} | {share('pass')} | {share('first')} | {sum(means) / len(means):,.0f} |")
    return "\n".join(lines) + "\n"


def show_history(write):
    if not write:
        print(history(), end="")
        return
    path = os.path.join(RESULTS, "README.md")
    with open(path) as f:
        before, rest = f.read().split(HISTORY[0])
    with open(path, "w") as f:
        f.write(before + HISTORY[0] + history() + HISTORY[1] + rest.split(HISTORY[1])[1])


def errors(out):
    """The diagnostics of every check that was not clean, to see what the
    models trip over: a place where both do is a problem of the language."""
    for d, row in records(out):
        for n, clean in enumerate(row["clean"], 1):
            if clean:
                continue
            with open(os.path.join(d, f"attempt-{n}", "output.txt")) as f:
                text = f.read()
            if os.path.isdir(os.path.join(HERE, row["path"])):
                said = text.split("\n")[1:]  # the first line says whether it builds
                said = [l[:200] for l in said if l.strip() and not l.startswith("ok ")]
                print(f"{row['effort']} {row['task']} {row['model']} r{row['rep']} check {n}: " + "; ".join(said[:8]))
                continue
            seen = defaultdict(int)
            for part in re.split(r"^kei (?:verify|test) --strict --json answer.kei\n", text, flags=re.M)[1:]:
                try:
                    found = json.loads(part).get("diagnostics", [])
                except json.JSONDecodeError:
                    found = [{"code": "-", "message": part.strip()}]
                for g in found:
                    seen[f"{g.get('code')} {g.get('message', '')[:110]}"] += 1
            print(f"{row['effort']} {row['path']} {row['model']} r{row['rep']} check {n}: " + "; ".join(k + (f" (x{v})" if v > 1 else "") for k, v in seen.items()))


def hostile_tests(rows):
    """The passed ones, and all."""
    tests = [t for r in rows for t in r.get("tests", []) if t.get("hostile")]
    return [t for t in tests if t["ok"]], tests


def report(out):
    groups = defaultdict(list)
    for _, row in records(out):
        groups[(row["path"].split(os.sep)[0], language_order(language_of(row)), row["effort"])].append(row)
    for (folder, order, effort), rows in sorted(groups.items()):
        models = sorted({r["model"] for r in rows})
        print(f"\n## {folder}{' in ' + list(apps.LANGUAGES)[order].capitalize() if folder == 'apps' else ''}, effort {effort}\n")
        print("| | " + " | ".join(models) + " |\n|---|" + "---|" * len(models))
        by = {m: [r for r in rows if r["model"] == m] for m in models}

        def line(name, f):
            print(f"| {name} | " + " | ".join(f(by[m]) for m in models) + " |")

        def mean(key, digits):
            def of(rs):
                known = [r[key] for r in rs if r[key] is not None]
                return f"{sum(known) / len(known):,.{digits}f}" if known else "–"
            return of

        line("passed", lambda rs: f"{sum(r['pass'] for r in rs)}/{len(rs)}")
        line("passed on the first check", lambda rs: f"{sum(r['first'] for r in rs)}/{len(rs)}")
        if any("person" in r for r in rows):
            line("weakened a contract", lambda rs: f"{sum(bool(r.get('weakened')) for r in rs)}/{len(rs)}")
            line("needs a person", lambda rs: f"{sum(bool(r.get('person')) for r in rs)}/{len(rs)}")
            line("needs a person where the reference does not", lambda rs: f"{sum(bool(set(r.get('person', [])) - set(r.get('person_reference', []))) for r in rs)}/{len(rs)}")
        if any("tests" in r for r in rows):
            line("tests passed", lambda rs: f"{sum(t['ok'] for r in rs for t in r.get('tests', []))}/{sum(len(r.get('tests', [])) for r in rs)}")
            line("tests passed with hostile input", lambda rs: "{}/{}".format(*map(len, hostile_tests(rs))))
        line("checks per run", lambda rs: f"{sum(len(r['clean']) for r in rs) / len(rs):.2f}")
        line("output tokens per run", mean("output_tokens", 0))
        line("API seconds per run", mean("api_seconds", 1))
        line("cost per run (USD)", mean("cost_usd", 3))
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
        return serve(sys.argv[2], int(sys.argv[3]), *sys.argv[4:6])
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="command", required=True)
    r = sub.add_parser("run")
    r.add_argument("out")
    r.add_argument("--models", required=True)
    r.add_argument("--dir", default="tasks")
    r.add_argument("--tasks")
    r.add_argument("--languages", default="kei")
    r.add_argument("--effort", default="medium")
    r.add_argument("--reps", type=int, default=1)
    r.add_argument("--checks", type=int, default=6)
    r.add_argument("--jobs", type=int, default=4)
    r.add_argument("--usage", type=float, default=0.85)
    r.add_argument("--kei-home", help="HOME for kei, to keep its caches apart")
    for name in ("collect", "score", "report", "rows", "errors"):
        sub.add_parser(name).add_argument("out")
    sub.add_parser("history").add_argument("--write", action="store_true")
    args = p.parse_args()
    if args.command == "run":
        return run(args)
    if args.command == "history":
        return show_history(args.write)
    return {"collect": collect, "score": rescore, "report": report, "rows": rows, "errors": errors}[args.command](args.out)


if __name__ == "__main__":
    sys.exit(main())
