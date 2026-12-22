#!/usr/bin/env python3
"""Kei vericoding benchmark: make prompts from the tasks and score answers.

A task is a Kei file under bench/ai/tasks/ with a reference solution. The
prompt keeps its comments, types, imports, spec fns and the signature and
contract of every `pub fn`, and drops every body the model has to write
(plus private helpers and lemmas, which are part of the reference proof).

An answer passes when `kei cert --strict` on it reports `ok`, and every
public function the task asks for

  * exists with the same signature, requires and ensures (a `decreases`
    clause may be added),
  * reaches the level the reference reaches (normally "proved+tested"),

and every spec fn, type and contract-free public function the task gives
is unchanged, with no escapes, assumptions or externs.

  score.py prompt TASK [--with-spec]   print the prompt for one task
  score.py score TASK ANSWER [--json] [--frozen]
                                       score an answer file; --frozen leaves
                                       contract checks to `kei spec-lock`
  score.py selftest [TASK...] [--frozen]
                                       check every reference scores as passing;
                                       --frozen: also against its own frozen
                                       contracts
  score.py list                        list the task names
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
TASKS = os.path.join(HERE, "tasks")
ROOT = os.path.dirname(os.path.dirname(HERE))


def kei():
    exe = os.environ.get("KEI")
    if exe:
        return exe
    built = os.path.join(ROOT, "target", "kei")
    return built if os.path.exists(built) else "kei"


def task_path(name):
    if os.path.exists(name):
        return name
    for f in sorted(os.listdir(TASKS)):
        if f == name or f == name + ".kei" or f.startswith(name + "-"):
            return os.path.join(TASKS, f)
    sys.exit(f"no task {name!r}")


def task_names():
    return [f[:-4] for f in sorted(os.listdir(TASKS)) if f.endswith(".kei")]


# --- prompts ---------------------------------------------------------------

ITEM = re.compile(r"^(pub\s+)?(opaque\s+)?(spec\s+fn|lemma\s+fn|fn|struct|enum|type|import|example)\b")


def items(src):
    """Split a formatted Kei file into top-level items: (kind, pub, lines)."""
    lines = src.split("\n")
    out = []
    i = 0
    while i < len(lines):
        line = lines[i]
        m = ITEM.match(line)
        if not m:
            out.append(("text", False, [line]))
            i += 1
            continue
        kind = re.sub(r"\s+", " ", m.group(3))
        start = i
        depth = 0
        while i < len(lines):
            line = lines[i]
            depth += line.count("{") - line.count("}")
            i += 1
            if kind in ("import", "type") and "{" not in line:
                break
            if depth == 0 and line.rstrip().endswith("}") and (i - 1 == start or line == "}"):
                break
        out.append((kind, bool(m.group(1)), lines[start:i]))
    return out


def has_contract(lines):
    return any(re.match(r"\s+(requires|ensures)\b", l) for l in lines)


def strip_body(lines):
    """Keep a function's signature and contract; replace its body."""
    head = []
    for l in lines:
        if l == "{":
            break
        head.append(l)
    return head + ["{", "    // write the body", "}"]


def prompt_text(path, with_spec=False):
    src = open(path).read()
    kept = []
    for kind, pub, lines in items(src):
        if kind in ("lemma fn", "example"):
            continue
        if kind == "fn":
            if not pub:
                continue
            if has_contract(lines):
                kept.append("\n".join(strip_body(lines)))
                continue
        kept.append("\n".join(lines))
    body = re.sub(r"\n{3,}", "\n\n", "\n".join(kept)).strip() + "\n"
    parts = []
    if with_spec:
        spec = subprocess.run([kei(), "spec"], capture_output=True, text=True, check=True).stdout
        parts.append(spec)
    parts.append(
        "Complete this Kei file. Write the body of every function marked "
        "`// write the body` so that `kei verify --strict` proves it and "
        "`kei test` passes. Do not change any signature, requires, ensures, "
        "type or spec fn that is given. You may add private helper "
        "functions, spec fns, lemma fns, loop invariants, asserts and a "
        "`decreases` clause. Do not "
        "use `assume` or `extern`. Answer with the whole file in one ```kei "
        "block.\n\n```kei\n" + body + "```\n"
    )
    return "\n".join(parts)


# --- scoring ---------------------------------------------------------------


def cert(path):
    r = subprocess.run([kei(), "cert", "--strict", path], capture_output=True, text=True)
    try:
        return json.loads(r.stdout)
    except json.JSONDecodeError:
        return {"ok": False, "functions": [], "definitions": [], "diagnostics": [{"message": (r.stdout + r.stderr).strip()[-2000:]}]}


def same_file(a, b):
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


def contract_key(c):
    """A contract without its `decreases` clause, which an answer may add:
    a recursive body needs one, and termination is proved either way."""
    return [l.strip() for l in c["text"] if not l.strip().startswith("decreases")]


def required(ref):
    """What an answer must reproduce, read from the reference certificate."""
    fns = {}
    given = {}
    for f in ref["functions"]:
        if not f.get("public") or f.get("kind") not in ("function",):
            continue
        c = f["contract"]
        if c["requires"] == 0 and c["ensures"] == 0:
            given[f["name"]] = f["body_hash"]
        else:
            fns[f["name"]] = (contract_key(c), f["level"])
    defs = {d["name"]: d["hash"] for d in ref.get("definitions", [])}
    return fns, given, defs


def frozen_copy(task, answer, tmp):
    """Put the answer next to the reference's `kei spec-lock` record, so
    that `kei cert` itself refuses a changed contract (roadmap X5)."""
    name = os.path.basename(task)
    os.makedirs(os.path.join(tmp, "ref"))
    shutil.copy(task, os.path.join(tmp, "ref", name))
    subprocess.run([kei(), "spec-lock", os.path.join(tmp, "ref", name)], capture_output=True, check=True)
    dst = os.path.join(tmp, name)
    shutil.copy(answer, dst)
    shutil.copy(os.path.join(tmp, "ref", name[:-4] + ".spec"), dst[:-4] + ".spec")
    return dst


def score(task, answer, frozen=False, ref=None):
    """Scores an answer. `ref` is the reference's certificate, if it is at hand."""
    if frozen:
        with tempfile.TemporaryDirectory() as tmp:
            return score_with(task, frozen_copy(task, answer, tmp), True, ref)
    return score_with(task, answer, False, ref)


def score_with(task, answer, frozen, ref):
    ref = ref or cert(task)
    if not ref.get("ok"):
        return {"task": os.path.basename(task), "pass": False, "problems": ["reference does not pass: " + json.dumps(ref.get("diagnostics"))[:500]]}
    fns, given, defs = required(ref)
    # a reference scored as its own answer (selftest) has one certificate
    got = ref if same_file(task, answer) else cert(answer)
    problems = []
    if not got.get("ok"):
        msgs = [d.get("message", "") for d in got.get("diagnostics", [])][:5]
        problems.append("kei cert --strict is not ok: " + "; ".join(msgs))
    for key in ("escapes", "assumed", "trusted_externs"):
        if got.get(key):
            problems.append(f"{key}: {got[key]}")
    have = {f["name"]: f for f in got.get("functions", [])}
    for name, (h, level) in fns.items():
        f = have.get(name)
        if f is None or not f.get("public"):
            problems.append(f"missing pub fn {name}")
            continue
        if not frozen and contract_key(f["contract"]) != h:
            problems.append(f"contract of {name} changed")
        if f["level"] != level:
            problems.append(f"{name} is {f['level']}, needs {level}")
        if f.get("diverges"):
            problems.append(f"{name} may not terminate")
    for name, h in ({} if frozen else given).items():
        f = have.get(name)
        if f is None or f.get("body_hash") != h:
            problems.append(f"given function {name} changed")
    have_defs = {d["name"]: d["hash"] for d in got.get("definitions", [])}
    for name, h in ({} if frozen else defs).items():
        if have_defs.get(name) != h:
            problems.append(f"given definition {name} changed")
    return {"task": os.path.basename(task), "pass": not problems, "problems": problems}


def selftest(names, frozen=False):
    """Scores every reference as an answer to its own task and, with `frozen`,
    to its own frozen contracts. Its certificate is made once for both."""
    paths = [task_path(n) for n in (names or task_names())]

    def results_of(path):
        ref = cert(path)
        return [score(path, path, f, ref) for f in ([False, True] if frozen else [False])]

    # half the cores: each `kei cert` runs the solver in parallel itself
    with ThreadPoolExecutor(max_workers=max(1, (os.cpu_count() or 2) // 2)) as ex:
        rows = list(ex.map(results_of, paths))
    failed = 0
    for what, results in zip(("", " with frozen contracts"), zip(*rows)):
        bad = [r for r in results if not r["pass"]]
        failed += len(bad)
        for r in bad:
            print(f"FAIL {r['task']}{what}: {'; '.join(r['problems'])}")
        print(f"{len(results) - len(bad)}/{len(results)} references pass{what}")
    return 1 if failed else 0


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    cmd = argv[1]
    if cmd == "list":
        print("\n".join(task_names()))
    elif cmd == "prompt" and len(argv) >= 3:
        sys.stdout.write(prompt_text(task_path(argv[2]), "--with-spec" in argv))
    elif cmd == "score" and len(argv) >= 4:
        r = score(task_path(argv[2]), argv[3], "--frozen" in argv)
        if "--json" in argv:
            print(json.dumps(r))
        else:
            print(("PASS " if r["pass"] else "FAIL ") + r["task"])
            for p in r["problems"]:
                print("  " + p)
        return 0 if r["pass"] else 1
    elif cmd == "selftest":
        return selftest([a for a in argv[2:] if a != "--frozen"], "--frozen" in argv)
    else:
        sys.exit(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
