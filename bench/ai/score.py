#!/usr/bin/env python3
"""Kei vericoding benchmark: make prompts from the tasks and score answers.

A task is a Kei file under bench/ai/tasks/ or bench/ai/hard/ with a reference
solution. The prompt keeps its comments, types, imports, spec fns and the
signature and contract of every `pub fn`, and drops every body the model has
to write (plus private helpers and lemmas, which are part of the reference
proof). Definitions that only the reference proof uses follow the line PROOF
below. A task under bench/ai/upkeep/ is a file that works and a change to it;
upkeep.py says how those are scored.

An answer passes when `kei cert --strict` on it reports `ok`, and every
public function the task asks for

  * exists with the same signature, requires and ensures (a `decreases`
    clause may be added),
  * reaches at least the level of the reference (normally "proved+tested"),

and every spec fn, type and contract-free public function the task gives
is unchanged, with no escapes, assumptions or externs.

  score.py prompt TASK [--with-spec]   print the prompt for one task
  score.py score TASK ANSWER [--json] [--frozen]
                                       score an answer file; --frozen leaves
                                       contract checks to `kei spec-lock`
  score.py selftest [TASK...] [--frozen]
                                       check that every reference scores as
                                       passing (by default those in tasks/);
                                       --frozen: also against its own frozen
                                       contracts
  score.py list                        list the task names in tasks/

--frozen says nothing about tasks in upkeep/, which change contracts.
"""

import functools
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
TASKS = os.path.join(HERE, "tasks")
HARD = os.path.join(HERE, "hard")
UPKEEP = os.path.join(HERE, "upkeep")
ROOT = os.path.dirname(os.path.dirname(HERE))
PROOF = "// The rest belongs to the reference proof: a prompt leaves it out."
# the levels of a certificate, from the weakest to the strongest
LEVELS = ("failed", "unverified", "tested", "proved(lean)", "proved(lean)+tested", "proved", "proved+tested")


def kei():
    exe = os.environ.get("KEI")
    if exe:
        return exe
    built = os.path.join(ROOT, "target", "kei")
    return built if os.path.exists(built) else "kei"


def task_path(name):
    if os.path.exists(name):
        return name
    for folder in (TASKS, HARD, UPKEEP):
        for f in sorted(os.listdir(folder)):
            if f == name or f == name + ".kei" or f.startswith(name + "-"):
                return os.path.join(folder, f)
    sys.exit(f"no task {name!r}")


def task_names():
    return [f[:-4] for f in sorted(os.listdir(TASKS)) if f.endswith(".kei")]


def in_upkeep(path):
    return os.path.dirname(os.path.abspath(path)) == UPKEEP


def upkeep():
    """The scorer of the tasks in upkeep/, which uses this module."""
    import upkeep as module

    return module


def kei_spec():
    return subprocess.run([kei(), "spec"], capture_output=True, text=True, check=True).stdout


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


def split_reference(path):
    """A reference: what the task gives, and what only its proof needs."""
    with open(path) as f:
        given, _, proof = f.read().partition(PROOF)
    return given, proof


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
    if in_upkeep(path):
        return (kei_spec() + "\n" if with_spec else "") + upkeep().prompt_text(path)
    kept = []
    for kind, pub, lines in items(split_reference(path)[0]):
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
        parts.append(kei_spec())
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


def run_kei(args, cwd=None, seconds=None):
    """kei's standard output and standard error, or None if it did not finish
    in time. The solvers it starts outlive it when it alone is killed, so
    this stops the whole group."""
    p = subprocess.Popen([kei()] + args, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    try:
        return p.communicate(timeout=seconds)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.communicate()
        return None


def cert(path, seconds=None):
    done = run_kei(["cert", "--strict", path], seconds=seconds)
    try:
        return json.loads(done[0] if done else "")
    except json.JSONDecodeError:
        why = "".join(done).strip()[-2000:] if done else f"not finished in {seconds} seconds"
        return {"ok": False, "functions": [], "definitions": [], "diagnostics": [{"message": why}]}


@functools.lru_cache(maxsize=None)
def reference(task):
    return cert(task)


def same_file(a, b):
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


def contract_key(c):
    """A contract without its `decreases` clause, which an answer may add:
    a recursive body needs one, and termination is proved either way."""
    return [l.strip() for l in c["text"] if not l.strip().startswith("decreases")]


def required(task, ref):
    """What an answer must reproduce, read from the reference certificate."""
    own = re.findall(r"^(?:pub )?(?:opaque )?(?:spec fn|fn|struct|enum|type) (\w+)", split_reference(task)[1], re.M)
    fns = {}
    given = {}
    for f in ref["functions"]:
        if not f.get("public") or f.get("kind") not in ("function",) or f["name"] in own:
            continue
        c = f["contract"]
        if c["requires"] == 0 and c["ensures"] == 0:
            given[f["name"]] = f["body_hash"]
        else:
            fns[f["name"]] = (contract_key(c), f["level"])
    # function literals are named after their place, and only bodies have them
    defs = {d["name"]: d["hash"] for d in ref.get("definitions", []) if d["name"] not in own and not re.match(r"(pre_of_)?lambda_\d", d["name"])}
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


def score(task, answer, frozen=False, seconds=None):
    if in_upkeep(task):
        return upkeep().score(task, answer, seconds)
    if frozen:
        with tempfile.TemporaryDirectory() as tmp:
            return score_with(task, frozen_copy(task, answer, tmp), True, seconds)
    return score_with(task, answer, False, seconds)


def score_with(task, answer, frozen, seconds):
    ref = reference(task)
    if not ref.get("ok"):
        return {"task": os.path.basename(task), "pass": False, "problems": ["reference does not pass: " + json.dumps(ref.get("diagnostics"))[:500]]}
    fns, given, defs = required(task, ref)
    # a reference scored as its own answer (selftest) has one certificate
    got = ref if same_file(task, answer) else cert(answer, seconds)
    problems = []
    if not got.get("ok"):
        msgs = [d.get("message", "") for d in got.get("diagnostics", [])][:5]
        problems.append("kei cert --strict is not ok: " + "; ".join(msgs))
        if not got.get("functions"):  # it does not compile, or kei did not finish
            return {"task": os.path.basename(task), "pass": False, "problems": problems}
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
        # tests that take too long leave a reference at "proved": more is welcome
        if LEVELS.index(f["level"]) < LEVELS.index(level):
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
        if in_upkeep(path):
            return [upkeep().selftest(path)] * (2 if frozen else 1)
        return [score(path, path, f) for f in ([False, True] if frozen else [False])]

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
