#!/usr/bin/env python3
"""Benchmark Kei: run time, binary size and build (verify) time.

    bench/bench.py                         # measure ./target/kei
    bench/bench.py --refs                  # also C / Go / Rust / Zig references
    bench/bench.py --base /path/to/kei     # compare with another kei; exit 1 on regression
    bench/bench.py --base /path/to/kei --refs --pr   # the same, for a pull request: measure only what can differ
    bench/bench.py --refs --readme bench/README.md   # rewrite the results table
    bench/bench.py --refs --site site/index.html --site site/en/index.html   # and the project page

With --base, every benchmark is built by both compilers and the binaries are
run interleaved on the same machine, so the comparison does not depend on how
fast the machine is. A regression is reported when the new compiler is slower
or bigger than the base by more than the thresholds below (and by more than a
small absolute amount, so that noise on tiny timings does not fail the run).
A smaller slowdown in run time (+10%) is reported as a warning, which shows in
the job summary and as a GitHub annotation but does not fail the run.
"""

import argparse
import concurrent.futures
import filecmp
import glob
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# name -> what it exercises (shown in the README table)
BENCHES = {
    "sieve": "array loops (sieve of Eratosthenes)",
    "records": "in-place updates on an array of structs",
    "strings": "string building and scanning",
    "maps": "hash maps with string and integer keys",
    "hashmap": "generic hash map with struct keys",
    "trees": "allocating and walking recursive trees",
    "msort": "merge sort of a million integers",
    "collatz": "integer arithmetic (Collatz chains)",
    "json": "parsing and encoding JSON (std/json)",
    "http": "parsing requests and writing responses (std/http)",
    "undo": "editing a document while keeping its last 100 versions",
    "graph": "searches that share one graph (breadth-first)",
    "versions": "a search tree that keeps every version",
    "nested": "updating one number deep inside nested structs",
}
# the same, in Japanese (shown on the Japanese project page)
BENCHES_JA = {
    "sieve": "配列のループ（エラトステネスの篩）",
    "records": "構造体の配列のその場更新",
    "strings": "文字列の組み立てと走査",
    "maps": "文字列キーと整数キーのマップ",
    "hashmap": "構造体をキーにするジェネリックなハッシュマップ",
    "trees": "再帰的な木の確保と走査",
    "msort": "100 万個の整数のマージソート",
    "collatz": "整数演算（コラッツ数列）",
    "json": "JSON の解析と出力（std/json）",
    "http": "リクエストの解析とレスポンスの書き出し（std/http）",
    "undo": "直前の 100 版を残しながらの文書の編集",
    "graph": "1 つのグラフを共有する幅優先探索",
    "versions": "すべての版を残す探索木",
    "nested": "入れ子の構造体の奥にある数の書き換え",
}
README_BEGIN = "<!-- bench:results:begin -->"
README_END = "<!-- bench:results:end -->"

# Thresholds: relative slowdown and absolute floor.
RUN_REL, RUN_ABS = 0.20, 0.010  # run time: +20% and +10 ms
WARN_REL, WARN_ABS = 0.10, 0.005  # run time warning: +10% and +5 ms
SIZE_REL = 0.05  # binary size: +5%
BUILD_REL, BUILD_ABS = 0.50, 1.0  # build/verify time: +50% and +1 s
BUILD_RUNS = 3  # interleaved build/verify rounds when comparing against --base


# Every comparison runs without the verification / C caches (KEI_NO_CACHE=1),
# so a slower verifier or compiler shows up even when the cache would hide it.
# The warm-cache time of `kei verify` is reported separately, for information.
COLD_ENV = dict(os.environ, KEI_NO_CACHE="1")
# The benchmarks measure the generated code, not the CPU level it targets:
# build for this machine's CPU (as compilers before ADR 0012 always did), so
# a base compiler and a new one are compared on equal terms.
COLD_ENV.setdefault("KEI_CPU", "native")


def try_timed(cmd, env=COLD_ENV):
    t = time.perf_counter()
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, env=env)
    dt = time.perf_counter() - t
    if p.returncode != 0:
        return None, (p.stdout + p.stderr).strip()
    return dt, (p.stdout + p.stderr).strip()


def timed(cmd):
    dt, out = try_timed(cmd)
    if dt is None:
        sys.exit(f"command failed: {' '.join(cmd)}\n{out}")
    return dt, out


def far_from_regression(new_s, base_s):
    """Whether one pair of build or verify times is enough: the new one is not
    even halfway to the threshold. Otherwise two more pairs are measured, so
    that one noisy sample never fails a pull request."""
    return new_s <= base_s * (1 + BUILD_REL / 2)


def build_benches(kei, base_kei, out, notes, *, adaptive=False):
    """Build every bench with `kei` (and `base_kei`, interleaved).

    Returns (new, base) where each maps bench -> (exe_path, median_build_s, size).
    If `base_kei` cannot build a benchmark (e.g. new syntax or stdlib), base
    comparison is skipped for that benchmark with a note instead of aborting.
    """
    os.makedirs(f"{out}/new", exist_ok=True)
    if base_kei:
        os.makedirs(f"{out}/base", exist_ok=True)
    # Warm up z3 / zig cc caches before timing so the first build does not
    # pay cold libc/compiler-rt compilation cost on a fresh CI runner.
    if BENCHES:
        timed([kei, "build", f"bench/{next(iter(BENCHES))}.kei", "-o", os.path.join(out, "_warmup")])

    new = {}
    base = {} if base_kei else None
    rounds = BUILD_RUNS if base_kei else 1
    for b in BENCHES:
        src = f"bench/{b}.kei"
        new_exe = os.path.join(out, "new", b)
        base_exe = os.path.join(out, "base", b) if base_kei else None
        new_dts = []
        base_dts = []
        base_ok = base_kei is not None
        for r in range(rounds):
            order = ("new", "base") if r % 2 == 0 else ("base", "new")
            for who in order:
                if who == "new":
                    dt, _ = timed([kei, "build", src, "-o", new_exe])
                    new_dts.append(dt)
                elif base_ok:
                    dt, err = try_timed([base_kei, "build", src, "-o", base_exe])
                    if dt is None:
                        base_ok = False
                        notes.append(f"{b}: base compiler could not build {src} (base comparison skipped)")
                        print(f"note: base could not build {src}:\n{err}", file=sys.stderr)
                    else:
                        base_dts.append(dt)
            if not base_ok:
                break
            if adaptive and r == 0 and base_dts and far_from_regression(new_dts[0], base_dts[0]):
                break
        new[b] = (new_exe, statistics.median(new_dts), os.path.getsize(new_exe))
        if base is not None and base_ok:
            base[b] = (base_exe, statistics.median(base_dts), os.path.getsize(base_exe))
    return new, base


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
    todo = [(b, lang) for lang in cmds if shutil.which(tools[lang])
            for b in BENCHES if os.path.exists(f"{ref}/{b}.{ext[lang]}")]

    def build(item):
        b, lang = item
        exe = os.path.join(out, f"{b}-{lang}")
        return exe, subprocess.run(cmds[lang](b, exe), cwd=out, capture_output=True, text=True)

    res = {}
    # one on each core: these builds are not timed
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        for (b, lang), (exe, p) in zip(todo, pool.map(build, todo)):
            if p.returncode == 0:
                res[(b, lang)] = (exe, os.path.getsize(exe))
            else:
                print(f"note: {lang} {b} did not build:\n{p.stderr}", file=sys.stderr)
    return res


def count_copies(kei, out):
    """How many shared buffers each benchmark copies before it writes to them,
    from a build with the runtime's counters (KEI_RC_STATS)."""
    env = dict(COLD_ENV, KEI_CC="cc -DKEI_RC_STATS")

    def count(b):
        exe = os.path.join(out, f"{b}-counted")
        for cmd in ([kei, "build", f"bench/{b}.kei", "-o", exe], [exe]):
            p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, env=env)
            if p.returncode != 0:
                sys.exit(f"command failed: {' '.join(cmd)}\n{p.stdout}{p.stderr}")
        m = re.search(r"^kei-rc: .* copy=(\d+)$", p.stderr, re.M)
        return int(m.group(1)) if m else 0  # nothing is counted without arrays

    # one on each core: these builds are not timed
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        return dict(zip(BENCHES, pool.map(count, BENCHES)))


def measure_bench(items, runs, once=()):
    """Run one benchmark's executables interleaved with alternating order.

    Those in `once` run a single time, for their output.
    """
    times = {who: [] for who, _ in items}
    outs = {}
    for who, exe in items:  # warm-up, and capture output
        dt, outs[who] = timed([exe])
        if who in once:
            times[who].append(dt)
    items = [(who, exe) for who, exe in items if who not in once]
    for r in range(runs):
        seq = items if r % 2 == 0 else list(reversed(items))
        for who, exe in seq:
            dt, _ = timed([exe])
            times[who].append(dt)
    return {who: statistics.median(v) for who, v in times.items()}, outs


def measure_verify(kei, base_kei, notes, *, adaptive=False):
    """Time `kei verify compiler/...` (interleaved median when comparing with base)."""
    if not base_kei:
        dt, _ = timed([kei, "verify", "compiler/..."])
        return {"new": dt, **measure_verify_warm(kei)}
    new_dts = []
    base_dts = []
    base_ok = True
    for r in range(BUILD_RUNS):
        order = ("new", "base") if r % 2 == 0 else ("base", "new")
        for who in order:
            if who == "new":
                dt, _ = timed([kei, "verify", "compiler/..."])
                new_dts.append(dt)
            elif base_ok:
                dt, err = try_timed([base_kei, "verify", "compiler/..."])
                if dt is None:
                    base_ok = False
                    notes.append("kei verify compiler/...: base compiler failed (base comparison skipped)")
                    print(f"note: base could not verify compiler/...:\n{err}", file=sys.stderr)
                else:
                    base_dts.append(dt)
        if not base_ok:
            break
        if adaptive and r == 0 and far_from_regression(new_dts[0], base_dts[0]):
            break
    vt = {"new": statistics.median(new_dts)}
    if base_ok:
        vt["base"] = statistics.median(base_dts)
    if adaptive:
        vt["rounds"] = len(new_dts)
    else:
        vt.update(measure_verify_warm(kei))
    return vt


def measure_verify_warm(kei):
    """Time `kei verify compiler/...` with a filled verification cache (informational)."""
    warm_env = {k: v for k, v in os.environ.items() if k != "KEI_NO_CACHE"}
    with tempfile.TemporaryDirectory() as home:
        warm_env["KEI_HOME"] = home
        if try_timed([kei, "verify", "compiler/..."], env=warm_env)[0] is None:
            return {}
        dt, _ = try_timed([kei, "verify", "compiler/..."], env=warm_env)
        return {} if dt is None else {"warm": dt, "again": measure_again(kei, warm_env)}


# What `measure_again` adds to a package.
ADDED = """
pub fn added_by_the_benchmark(n: Int) -> Int
    requires 0 <= n && n < 1000
    ensures result > n
{{
    return n + {}
}}
"""


def measure_again(kei, env):
    """The two waits of someone who works on the compiler (roadmap P9): for
    each of its packages, `kei verify` when nothing has changed, and when one
    function is new. `env` has a filled verification cache."""
    out = {}
    with tempfile.TemporaryDirectory() as tree:
        shutil.copytree(os.path.join(ROOT, "compiler"), os.path.join(tree, "compiler"))
        for name in sorted(os.listdir(os.path.join(tree, "compiler"))):
            pkg = os.path.join(tree, "compiler", name)
            files = glob.glob(os.path.join(pkg, "*.kei"))
            if not files:
                continue
            same = [try_timed([kei, "verify", pkg], env=env)[0] for _ in range(BUILD_RUNS)]
            largest = max(files, key=os.path.getsize)
            with open(largest) as f:
                text = f.read()
            added = []
            for i in range(BUILD_RUNS):
                with open(largest, "w") as f:
                    f.write(text + ADDED.format(i + 1))
                added.append(try_timed([kei, "verify", pkg], env=env)[0])
            with open(largest, "w") as f:
                f.write(text)
            if None in same + added:
                raise SystemExit(f"`kei verify compiler/{name}` failed")
            out[name] = {"same": statistics.median(same), "added": statistics.median(added)}
    return out


def again_table(again):
    lines = ["| package | nothing changed | one function added |", "|---|---:|---:|"]
    for name, t in again.items():
        lines.append(f"| compiler/{name} | {t['same']:.2f} s | {t['added']:.2f} s |")
    return "\n".join(lines) + "\n"


def readme_table(rows, langs, runs):
    """The results table for bench/README.md: Kei and every reference, in seconds."""
    names = {"c": "C", "go": "Go", "rust": "Rust", "zig": "Zig"}
    head = ["bench", "what it measures", "Kei"] + [names.get(lang, lang) for lang in langs]
    head += ["Kei copies", "Kei binary (bytes)"]
    lines = ["| " + " | ".join(head) + " |", "|---|---|" + "---:|" * (len(head) - 2)]
    for r in rows:
        c = [r["bench"], BENCHES[r["bench"]], f"{r['run_s']:.2f} s"]
        c += [f"{r['refs'][lang]:.2f} s" if lang in r["refs"] else "—" for lang in langs]
        c += [f"{r['copies']:,}", str(r["size"])]
        lines.append("| " + " | ".join(c) + " |")
    where = "a GitHub Actions `ubuntu-latest` runner" if os.environ.get("GITHUB_ACTIONS") else "this machine"
    commit = subprocess.run(["git", "rev-parse", "--short=12", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    tail = f"Run time, median of {runs} interleaved runs on {where}"
    if commit:
        tail += f", at commit `{commit}`"
    return "\n".join(lines) + "\n\n" + tail + ". A dash means there is no reference in that language. \"Kei copies\" counts the shared arrays and strings that were copied before a write.\n"


def readme_again(again):
    if not again:
        return ""
    return ("\nThe time of `kei verify` on each package of the compiler, with the proofs of the last run in the "
            f"cache (median of {BUILD_RUNS} runs on the same machine):\n\n" + again_table(again))


def write_readme(path, rows, langs, runs, again):
    """Replace the text between README_BEGIN and README_END in `path`."""
    with open(path) as f:
        text = f.read()
    i, j = text.find(README_BEGIN), text.find(README_END)
    if i < 0 or j < i:
        sys.exit(f"{path}: no {README_BEGIN} ... {README_END} block")
    text = text[: i + len(README_BEGIN)] + "\n" + readme_table(rows, langs, runs) + readme_again(again) + text[j:]
    with open(path, "w") as f:
        f.write(text)


SITE_BEGIN = "<!-- bench:site:begin -->"
SITE_END = "<!-- bench:site:end -->"


def site_chart(rows, langs, ja):
    """The run-time chart of the project page: every benchmark, every reference."""
    names = {"c": "C", "go": "Go", "rust": "Rust", "zig": "Zig"}
    out = []
    for r in rows:
        bars = [("Kei", r["run_s"])] + sorted((names.get(lang, lang), r["refs"][lang]) for lang in langs if lang in r["refs"])
        top = max(v for _, v in bars) or 1.0
        what = (BENCHES_JA if ja else BENCHES)[r["bench"]]
        out.append(f'<div class="group"><div class="group-name">{r["bench"]} · {what}</div>')
        for i, (name, v) in enumerate(bars):
            cls = "bar-row kei" if i == 0 else "bar-row"
            width = v / top * 100
            out.append(f'<div class="{cls}"><span>{name}</span><span class="track"><span class="bar" style="display:block;width:{width:.1f}%"></span></span><span class="v">{v:.2f} s</span></div>')
        out.append("</div>")
    commit = subprocess.run(["git", "rev-parse", "--short=12", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    if commit:
        url = f"https://github.com/keilang/kei-lang/tree/{commit}/bench"
        out.append(f'<p class="note">{"コミット" if ja else "At commit"} <a href="{url}"><code>{commit}</code></a>{"。" if ja else "."}</p>')
    return "\n".join(out)


def write_site(path, rows, langs):
    """Replace the chart between SITE_BEGIN and SITE_END in a page of site/."""
    with open(path) as f:
        text = f.read()
    i, j = text.find(SITE_BEGIN), text.find(SITE_END)
    if i < 0 or j < i:
        sys.exit(f"{path}: no {SITE_BEGIN} ... {SITE_END} block")
    ja = os.sep + "en" + os.sep not in os.path.abspath(path)
    text = text[: i + len(SITE_BEGIN)] + "\n" + site_chart(rows, langs, ja) + "\n" + text[j:]
    with open(path, "w") as f:
        f.write(text)


def pct(new_v, base_v):
    if base_v <= 0:
        return "—"
    return f"{(new_v / base_v - 1) * 100:+.0f}%"


def verify_report(vt, problems):
    if "base" in vt and vt["new"] > vt["base"] * (1 + BUILD_REL) and vt["new"] - vt["base"] > BUILD_ABS:
        problems.append(f"kei verify compiler/...: {vt['base']:.1f}s -> {vt['new']:.1f}s")

    report = ""
    if vt:
        report += f"\n\n`kei verify compiler/...`: {vt['new']:.1f}s"
        if "base" in vt:
            report += f" (base {vt['base']:.1f}s, {pct(vt['new'], vt['base'])})"
        report += " without cache"
        if "warm" in vt:
            report += f"; {vt['warm']:.1f}s with a warm verification cache"
        if "rounds" in vt:
            report += " (one run)" if vt["rounds"] == 1 else f" (median of {vt['rounds']} runs)"
        if vt.get("again"):
            report += "\n\n" + again_table(vt["again"])
    return report


def finish(a, report, rows, vt, problems, warnings, notes):
    if notes:
        report += "\n**Notes:**\n" + "".join(f"- {n}\n" for n in notes)
    if problems:
        report += "\n**Regressions:**\n" + "".join(f"- {p}\n" for p in problems)
    if warnings:
        report += "\n**Warnings** (slower by 10% or more):\n" + "".join(f"- {w}\n" for w in warnings)
    if a.base and not problems and not warnings:
        report += "\nNo regression against the base.\n"
    print(report)
    if os.environ.get("GITHUB_ACTIONS"):
        for w in warnings:
            print(f"::warning title=Benchmark slower::{w}")
    if a.markdown:
        with open(a.markdown, "a") as f:
            f.write("## Benchmarks\n\n" + report + "\n")
    if a.json:
        out_data = {"rows": rows, "verify_s": vt, "problems": problems, "warnings": warnings}
        if notes:
            out_data["notes"] = notes
        with open(a.json, "w") as f:
            json.dump(out_data, f, indent=2)
    sys.exit(1 if problems else 0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kei", default=os.path.join(ROOT, "target/kei"))
    ap.add_argument("--base", help="base kei binary to compare against")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--refs", action="store_true", help="also run C/Go/Rust/Zig references")
    ap.add_argument("--pr", action="store_true",
                    help="with --base, measure only what can differ: a program that both compilers build to the same "
                         "bytes and the references run once, for their output, and builds repeat near a regression")
    verify = ap.add_mutually_exclusive_group()
    verify.add_argument("--pr-verify", action="store_true",
                        help="only compare cold verification times, repeating near a regression")
    verify.add_argument("--verify", action="store_true", help="also time `kei verify compiler/...`")
    ap.add_argument("--json", help="write results as JSON to this file")
    ap.add_argument("--markdown", help="append a Markdown report to this file")
    ap.add_argument("--readme", help="rewrite the results table between the bench:results markers in this file")
    ap.add_argument("--site", action="append", default=[], help="rewrite the run-time chart between the bench:site markers in this page (repeatable)")
    a = ap.parse_args()

    kei = os.path.abspath(a.kei)
    base_kei = os.path.abspath(a.base) if a.base else None
    if not base_kei and (a.pr or a.pr_verify):
        ap.error("--pr and --pr-verify require --base")
    notes = []
    if (a.pr or a.pr_verify) and filecmp.cmp(kei, base_kei, shallow=False):
        notes.append("this commit's kei is the base's, byte for byte: there is nothing to compare")
        base_kei = None
    if a.pr_verify:
        vt = measure_verify(kei, base_kei, notes, adaptive=True) if base_kei else {}
        problems = []
        finish(a, verify_report(vt, problems).strip(), [], vt, problems, [], notes)

    with tempfile.TemporaryDirectory(prefix="kei-bench-") as tmp:
        new, base = build_benches(kei, base_kei, tmp, notes, adaptive=a.pr)
        refs = build_refs(tmp) if a.refs else {}
        same = {b for b in base or {} if a.pr and filecmp.cmp(new[b][0], base[b][0], shallow=False)}
        if same:
            notes.append(f"the same program from both compilers, byte for byte (run once): {', '.join(sorted(same))}")

        med = {}
        outs = {}
        for b in BENCHES:
            items = [("new", new[b][0])]
            if base and b in base and b not in same:
                items.append(("base", base[b][0]))
            for (bb, lang), v in sorted(refs.items()):
                if bb == b:
                    items.append((lang, v[0]))
            once = {who for who, _ in items if a.pr and (who not in ("new", "base") or b in same or not base_kei)}
            b_med, b_outs = measure_bench(items, a.runs, once)
            if b in same:
                b_med["base"] = b_med["new"]
            for who, val in b_med.items():
                med[(who, b)] = val
            for who, val in b_outs.items():
                outs[(who, b)] = val

        problems = []
        for (who, b), o in outs.items():
            if o != outs[("new", b)]:
                problems.append(f"{b}: output of {who} ({o!r}) differs from kei ({outs[('new', b)]!r})")

        vt = measure_verify(kei, base_kei, notes) if a.verify else {}
        copies = count_copies(kei, tmp) if a.readme else {}

    rows = []
    warnings = []
    for b in BENCHES:
        r = {
            "bench": b,
            "run_s": med[("new", b)],
            "size": new[b][2],
            "build_s": new[b][1],
            "refs": {lang: med[(lang, b)] for (bb, lang) in refs if bb == b},
        }
        if b in copies:
            r["copies"] = copies[b]
        if base and b in base:
            r.update(base_run_s=med[("base", b)], base_size=base[b][2], base_build_s=base[b][1])
            if r["run_s"] > r["base_run_s"] * (1 + RUN_REL) and r["run_s"] - r["base_run_s"] > RUN_ABS:
                problems.append(f"{b}: run time {r['base_run_s']:.3f}s -> {r['run_s']:.3f}s")
            elif r["run_s"] > r["base_run_s"] * (1 + WARN_REL) and r["run_s"] - r["base_run_s"] > WARN_ABS:
                warnings.append(f"{b}: run time {r['base_run_s']:.3f}s -> {r['run_s']:.3f}s "
                                f"({pct(r['run_s'], r['base_run_s'])})")
            if r["size"] > r["base_size"] * (1 + SIZE_REL):
                problems.append(f"{b}: binary size {r['base_size']} -> {r['size']} bytes")
            if r["build_s"] > r["base_build_s"] * (1 + BUILD_REL) and r["build_s"] - r["base_build_s"] > BUILD_ABS:
                problems.append(f"{b}: build time {r['base_build_s']:.2f}s -> {r['build_s']:.2f}s")
        rows.append(r)
    langs = sorted({lang for (_, lang) in refs})
    head = ["bench", "kei run (s)"]
    if base is not None:
        head += ["base run (s)", "change"]
    head += [f"{lang} (s)" for lang in langs] + ["size (bytes)"]
    if base is not None:
        head += ["base size"]
    head += ["build (s)"]
    if base is not None:
        head += ["base build (s)"]
    lines = ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
    for r in rows:
        has_base = "base_run_s" in r
        c = [r["bench"], f"{r['run_s']:.3f}"]
        if base is not None:
            c += [f"{r['base_run_s']:.3f}", pct(r["run_s"], r["base_run_s"])] if has_base else ["—", "—"]
        c += [f"{r['refs'][lang]:.3f}" if lang in r["refs"] else "—" for lang in langs]
        c += [str(r["size"])]
        if base is not None:
            c += [str(r["base_size"]) if has_base else "—"]
        c += [f"{r['build_s']:.2f}"]
        if base is not None:
            c += [f"{r['base_build_s']:.2f}" if has_base else "—"]
        lines.append("| " + " | ".join(c) + " |")
    report = "\n".join(lines)
    report += verify_report(vt, problems)
    report += f"\n\nProgram run times are medians of {a.runs} interleaved runs on the same machine"
    report += "; the references ran once, for their output.\n" if a.pr and refs else ".\n"
    if a.readme:
        write_readme(a.readme, rows, langs, a.runs, vt.get("again"))
    for page in a.site:
        write_site(page, rows, langs)
    finish(a, report, rows, vt, problems, warnings, notes)


if __name__ == "__main__":
    main()
