#!/usr/bin/env python3
"""Benchmark Kei: run time, binary size and build (verify) time.

    bench/bench.py                         # measure ./target/release/kei
    bench/bench.py --refs                  # also C / Go / Rust / Zig references
    bench/bench.py --base /path/to/kei     # compare with another kei; exit 1 on regression

With --base, every benchmark is built by both compilers and the binaries are
run interleaved on the same machine, so the comparison does not depend on how
fast the machine is. A regression is reported when the new compiler is slower
or bigger than the base by more than the thresholds below (and by more than a
small absolute amount, so that noise on tiny timings does not fail the run).
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCHES = ["sieve", "records", "strings"]

# Thresholds: relative slowdown and absolute floor.
RUN_REL, RUN_ABS = 0.20, 0.010  # run time: +20% and +10 ms
SIZE_REL = 0.05  # binary size: +5%
BUILD_REL, BUILD_ABS = 0.50, 1.0  # build/verify time: +50% and +1 s


def sh(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, check=True, capture_output=True, text=True, **kw)


def timed(cmd):
    t = time.perf_counter()
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    dt = time.perf_counter() - t
    if p.returncode != 0:
        sys.exit(f"command failed: {' '.join(cmd)}\n{p.stdout}{p.stderr}")
    return dt, (p.stdout + p.stderr).strip()


def build_kei(kei, out):
    """Build every bench with `kei`; return {bench: (path, build_seconds, size)}."""
    res = {}
    for b in BENCHES:
        exe = os.path.join(out, b)
        dt, _ = timed([kei, "build", f"bench/{b}.kei", "-o", exe])
        res[b] = (exe, dt, os.path.getsize(exe))
    return res


def build_refs(out):
    """Build the hand-written references that have a toolchain installed."""
    ref = os.path.join(ROOT, "bench", "ref")
    cmds = {
        "c": lambda b, exe: ["cc", "-O2", "-o", exe, f"{ref}/{b}.c"],
        "go": lambda b, exe: ["go", "build", "-o", exe, f"{ref}/{b}.go"],
        "rust": lambda b, exe: ["rustc", "-C", "opt-level=3", "-o", exe, f"{ref}/{b}.rs"],
        "zig": lambda b, exe: ["zig", "build-exe", "-O", "ReleaseFast", "-lc", f"-femit-bin={exe}", f"{ref}/{b}.zig"],
    }
    tools = {"c": "cc", "go": "go", "rust": "rustc", "zig": "zig"}
    ext = {"c": "c", "go": "go", "rust": "rs", "zig": "zig"}
    res = {}
    for lang, mk in cmds.items():
        if not shutil.which(tools[lang]):
            continue
        for b in BENCHES:
            if not os.path.exists(f"{ref}/{b}.{ext[lang]}"):
                continue
            exe = os.path.join(out, f"{b}-{lang}")
            p = subprocess.run(mk(b, exe), cwd=out, capture_output=True, text=True)
            if p.returncode == 0:
                res[(b, lang)] = (exe, os.path.getsize(exe))
            else:
                print(f"note: {lang} {b} did not build:\n{p.stderr}", file=sys.stderr)
    return res


def measure(exes, runs):
    """Run every executable `runs` times, interleaved; return median seconds and output."""
    times = {k: [] for k in exes}
    outs = {}
    for k, exe in exes.items():  # warm-up, and capture output
        _, outs[k] = timed([exe])
    for _ in range(runs):
        for k, exe in exes.items():
            dt, _ = timed([exe])
            times[k].append(dt)
    return {k: statistics.median(v) for k, v in times.items()}, outs


def verify_time(kei):
    dt, _ = timed([kei, "verify", "compiler/..."])
    return dt


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kei", default=os.path.join(ROOT, "target/release/kei"))
    ap.add_argument("--base", help="base kei binary to compare against")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--refs", action="store_true", help="also run C/Go/Rust/Zig references")
    ap.add_argument("--verify", action="store_true", help="also time `kei verify compiler/...`")
    ap.add_argument("--json", help="write results as JSON to this file")
    ap.add_argument("--markdown", help="append a Markdown report to this file")
    a = ap.parse_args()

    tmp = tempfile.mkdtemp(prefix="kei-bench-")
    os.makedirs(f"{tmp}/new")
    new = build_kei(os.path.abspath(a.kei), f"{tmp}/new")
    base = None
    if a.base:
        os.makedirs(f"{tmp}/base")
        base = build_kei(os.path.abspath(a.base), f"{tmp}/base")
    refs = build_refs(tmp) if a.refs else {}

    exes = {("new", b): v[0] for b, v in new.items()}
    if base:
        exes.update({("base", b): v[0] for b, v in base.items()})
    exes.update({(lang, b): v[0] for (b, lang), v in refs.items()})
    med, outs = measure(exes, a.runs)

    problems = []
    for (who, b), o in outs.items():
        if o != outs[("new", b)]:
            problems.append(f"{b}: output of {who} ({o!r}) differs from kei ({outs[('new', b)]!r})")

    vt = {}
    if a.verify:
        vt["new"] = verify_time(a.kei)
        if base:
            vt["base"] = verify_time(a.base)

    rows = []
    for b in BENCHES:
        r = {
            "bench": b,
            "run_s": med[("new", b)],
            "size": new[b][2],
            "build_s": new[b][1],
            "refs": {lang: med[(lang, b)] for (bb, lang) in refs if bb == b},
        }
        if base:
            r.update(base_run_s=med[("base", b)], base_size=base[b][2], base_build_s=base[b][1])
            if r["run_s"] > r["base_run_s"] * (1 + RUN_REL) and r["run_s"] - r["base_run_s"] > RUN_ABS:
                problems.append(f"{b}: run time {r['base_run_s']:.3f}s -> {r['run_s']:.3f}s")
            if r["size"] > r["base_size"] * (1 + SIZE_REL):
                problems.append(f"{b}: binary size {r['base_size']} -> {r['size']} bytes")
            if r["build_s"] > r["base_build_s"] * (1 + BUILD_REL) and r["build_s"] - r["base_build_s"] > BUILD_ABS:
                problems.append(f"{b}: build time {r['base_build_s']:.2f}s -> {r['build_s']:.2f}s")
        rows.append(r)
    if "base" in vt and vt["new"] > vt["base"] * (1 + BUILD_REL) and vt["new"] - vt["base"] > BUILD_ABS:
        problems.append(f"kei verify compiler/...: {vt['base']:.1f}s -> {vt['new']:.1f}s")

    langs = sorted({lang for (_, lang) in refs})
    head = ["bench", "kei run (s)"]
    if base:
        head += ["base run (s)", "change"]
    head += [f"{lang} (s)" for lang in langs] + ["size (bytes)"]
    if base:
        head += ["base size"]
    head += ["build (s)"]
    lines = ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
    for r in rows:
        c = [r["bench"], f"{r['run_s']:.3f}"]
        if base:
            c += [f"{r['base_run_s']:.3f}", f"{(r['run_s'] / r['base_run_s'] - 1) * 100:+.0f}%"]
        c += [f"{r['refs'][lang]:.3f}" if lang in r["refs"] else "—" for lang in langs]
        c += [str(r["size"])]
        if base:
            c += [str(r["base_size"])]
        c += [f"{r['build_s']:.2f}"]
        lines.append("| " + " | ".join(c) + " |")
    report = "\n".join(lines)
    if vt:
        report += f"\n\n`kei verify compiler/...`: {vt['new']:.1f}s"
        if "base" in vt:
            report += f" (base {vt['base']:.1f}s)"
    report += f"\n\nMedian of {a.runs} interleaved runs on the same machine.\n"
    if problems:
        report += "\n**Regressions:**\n" + "".join(f"- {p}\n" for p in problems)
    elif base:
        report += "\nNo regression against the base.\n"
    print(report)
    if a.markdown:
        with open(a.markdown, "a") as f:
            f.write("## Benchmarks\n\n" + report + "\n")
    if a.json:
        with open(a.json, "w") as f:
            json.dump({"rows": rows, "verify_s": vt, "problems": problems}, f, indent=2)
    shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
