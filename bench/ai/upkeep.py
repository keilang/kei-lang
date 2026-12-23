"""Tasks in which a model changes a file that works: the part of score.py for
bench/ai/upkeep/.

A task is `upkeep/NN-name.kei`, a file that `kei cert --strict` accepts. Its
first comment is the request. `upkeep/after/NN-name.kei` is the reference: the
same file after the change and, below the line CHECKS, code that checks an
answer.

An answer passes when `kei cert --strict` accepts it without escapes, and with
the checks added

  * every function `kept_NAME` is proved. There is one for each public
    function with a contract: it has the old contract and calls the function,
    so the new contract still promises all that the old one did,
  * every function of the checks is proved, so the new contracts promise what
    the task asks for,
  * `main` of the checks prints what it prints with the reference.

These lines in the checks say more:

  // changes: NAME ...   what the task asks to change: no `kept_NAME`, and a
                         type or spec fn may differ. All others must not.
  // longest: N          no function may have more than N lines
  // seconds: N          `main` must end in N seconds

Besides, the result has `weakened`, the functions whose old contract is no
longer promised, and `person`, why `kei review` would ask a person to read the
change (its `trust_blockers`).
"""

import functools
import json
import os
import re
import subprocess
import tempfile

import score as scorer

CHECKS = "// The rest checks the answer: a prompt leaves it out."
SIGNATURE = re.compile(r"^(?:pub )?fn (\w+)(<[^(]*>)?\((.*)\)(?: -> (.+?))?(?: \{)?$")


def reference_path(task):
    return os.path.join(scorer.UPKEEP, "after", os.path.basename(task))


def read(path):
    with open(path) as f:
        return f.read()


def checks_of(task):
    """The code that checks an answer, and what its `// key: ...` lines say."""
    checks = read(reference_path(task)).partition(CHECKS)[2]
    return checks, dict(re.findall(r"^// (changes|longest|seconds): (.+)$", checks, re.M))


def prompt_text(task):
    return (
        "Change this Kei file as its first comment asks. `kei verify --strict` "
        "must prove the new file and `kei test` must pass. Keep every function, "
        "type and spec fn that the task does not ask to change: what a public "
        "function promises today it must still promise, and it must not ask "
        "more of its callers. You may add functions, spec fns, lemma fns, loop "
        "invariants, asserts and `decreases` clauses. Do not use `assume` or "
        "`extern`. Do not add a `main`, or names that start with `check_` or "
        "`kept_`. Answer with the whole file in one ```kei block.\n\n```kei\n"
        + read(task) + "```\n"
    )


def functions(src):
    """The functions of a file: {name: (public, lines)}."""
    out = {}
    for kind, pub, lines in scorer.items(src):
        m = SIGNATURE.match(lines[0]) if kind == "fn" else None
        if m:
            out[m.group(1)] = (pub, lines)
    return out


def split_params(text):
    """The names of the parameters, and whether each is `inout`."""
    parts, depth, start = [], 0, 0
    for i, c in enumerate(text + ","):
        if c in "(<[":
            depth += 1
        elif c in ")]" or c == ">" and text[i - 1] != "-":
            depth -= 1
        elif c == "," and depth == 0:
            parts.append(text[start:i].strip())
            start = i + 1
    return [(p.startswith("inout "), re.sub(r"^inout ", "", p).partition(":")[0]) for p in parts if p]


def kept(src, changes):
    """For each public function with a contract, one with the same contract
    that only calls it: it is proved if the contract still holds."""
    out = []
    for name, (pub, lines) in functions(src).items():
        if not pub or name in changes or not scorer.has_contract(lines):
            continue
        head = lines[: lines.index("{")]
        _, tparams, params, result = SIGNATURE.match(head[0]).groups()
        call = f"{name}({', '.join(('&' if inout else '') + p for inout, p in split_params(params))})"
        out.append("\n".join([f"fn kept_{name}{tparams or ''}({params})" + (f" -> {result}" if result else "")] + head[1:] + ["{", f"    {'return ' if result else ''}{call}", "}", ""]))
    return "\n".join(out)


def meaning(cert, src, changes):
    """The hash of each type, spec fn and function that a contract uses."""
    text = "\n".join(l for _, lines in functions(src).values() for l in lines if re.match(r"\s+(requires|ensures)\b", l))
    text += "\n".join("\n".join(lines) for kind, _, lines in scorer.items(src) if kind in ("spec fn", "struct", "enum", "type"))
    used = set(re.findall(r"\w+", text))
    have = {d["name"]: d["hash"] for d in cert.get("definitions", [])}
    have.update((f["name"], f["body_hash"]) for f in cert.get("functions", []) if f.get("body_hash") and f["name"] in used and f.get("kind") == "function" and not f["contract"]["ensures"])
    return {n: h for n, h in have.items() if n not in changes and re.search(rf"\b(?:fn|struct|enum|type) {re.escape(n)}\b", src)}


def output_of(path, seconds, tmp):
    """What the program prints, or why there is no output."""
    exe = os.path.join(tmp, "checked")
    built = scorer.run_kei(["build", "--strict", path, "-o", exe], seconds=600)
    if not os.path.exists(exe):
        return None, "the checks do not build: " + ("".join(built).strip()[:300] if built else "kei build did not finish")
    try:
        done = subprocess.run([exe], capture_output=True, text=True, timeout=seconds)
    except subprocess.TimeoutExpired:
        return None, f"`main` of the checks ran for more than {seconds} seconds"
    return done.stdout, None if done.returncode == 0 else f"`main` of the checks failed: {done.stderr.strip()[:300]}"


@functools.lru_cache(maxsize=None)
def expected(task):
    with tempfile.TemporaryDirectory() as tmp:
        out, why = output_of(reference_path(task), 60, tmp)
        if why:
            raise SystemExit(f"{reference_path(task)}: {why}")
        return out


def blockers(task, source):
    """Why `kei review` would not let the change through without a person."""
    with tempfile.TemporaryDirectory() as tmp:
        name = os.path.basename(task)

        def git(*args):
            subprocess.run(["git", "-c", "user.name=bench", "-c", "user.email=bench@localhost"] + list(args), cwd=tmp, check=True, capture_output=True)

        for text in (read(task), source):
            with open(os.path.join(tmp, name), "w") as f:
                f.write(text)
            if not os.path.exists(os.path.join(tmp, ".git")):
                git("init", "-q")
                git("add", name)
                git("commit", "-q", "-m", "before")
        done = scorer.run_kei(["review", "--base", "HEAD", "--json", name], cwd=tmp, seconds=600)
        try:
            return json.loads(done[0])["trust_blockers"] if done else ["not finished"]
        except (json.JSONDecodeError, KeyError):
            return ["no review"]


@functools.lru_cache(maxsize=None)
def reference_blockers(task):
    return blockers(task, read(reference_path(task)).partition(CHECKS)[0].rstrip("\n") + "\n")


def score(task, answer, seconds=None):
    problems, weakened = [], []

    def done(person=()):
        return {"task": os.path.basename(task), "pass": not problems, "problems": problems, "weakened": weakened, "person": list(person), "person_reference": reference_blockers(task)}

    before, source = read(task), read(answer).partition(CHECKS)[0].rstrip("\n") + "\n"
    checks, says = checks_of(task)
    changes = says.get("changes", "").split()
    taken = re.findall(r"^(?:pub )?(?:spec |lemma |opaque spec )?fn (main|(?:check|kept)_\w+)", source, re.M)
    if taken:
        problems.append("reserved names: " + ", ".join(taken))
        return done()
    with tempfile.TemporaryDirectory() as tmp:
        alone = os.path.join(tmp, "answer.kei")
        with open(alone, "w") as f:
            f.write(source)
        cert = scorer.cert(alone, seconds)
        if not cert.get("ok"):
            problems.append("kei cert --strict is not ok: " + "; ".join(d.get("message", "") for d in cert.get("diagnostics", [])[:5]))
            if not cert.get("functions"):
                return done()
        for key in ("escapes", "assumed", "trusted_externs"):
            if cert.get(key):
                problems.append(f"{key}: {cert[key]}")
        have = {f["name"]: f for f in cert["functions"]}
        lost = [n for n, (pub, _) in functions(before).items() if pub and not have.get(n, {}).get("public")]
        if lost:
            problems.append("missing pub fn: " + ", ".join(lost))
            return done()
        old = meaning(scorer.reference(task), before, changes)
        new = meaning(cert, source, changes) if old else {}
        moved = sorted(n for n, h in old.items() if new.get(n) != h)
        if moved:
            problems.append("given definitions changed: " + ", ".join(moved))
        limit = int(says.get("longest", 0))
        long = [n for n, (_, lines) in functions(source).items() if limit and len(lines) > limit]
        if long:
            problems.append(f"longer than {limit} lines: " + ", ".join(long))
        checked = os.path.join(tmp, "checked.kei")
        with open(checked, "w") as f:
            f.write(source + "\n" + kept(before, changes) + "\n" + checks)
        verified = scorer.run_kei(["verify", "--strict", "--json", checked], seconds=seconds)
        try:
            report = json.loads(verified[0] if verified else "")
        except json.JSONDecodeError:
            report = {"functions": [], "diagnostics": [{"message": "".join(verified)[:300] if verified else "not finished"}]}
        status = {f["name"]: f["status"] for f in report.get("functions", [])}
        if not status:
            problems.append("the checks do not compile with it: " + "; ".join(d["message"] for d in report["diagnostics"][:3]))
            return done(blockers(task, source))
        weakened = [n[5:] for n, s in status.items() if n.startswith("kept_") and s != "proved"]
        if weakened:
            problems.append("no longer promised: " + ", ".join(weakened))
        failed = [n for n, s in status.items() if n.startswith("check_") and s != "proved"]
        if failed:
            problems.append("not promised as the task asks: " + ", ".join(failed))
        if not problems:
            out, why = output_of(checked, int(says.get("seconds", 10)), tmp)
            if why or out != expected(task):
                problems.append(why or f"`main` of the checks prints {out!r}, not {expected(task)!r}")
        return done(blockers(task, source))


def selftest(task):
    """The reference passes, and the file as it was does not."""
    result = score(task, reference_path(task))
    if score(task, task)["pass"]:
        result["problems"].append("the unchanged file passes")
    return dict(result, **{"pass": not result["problems"]})
