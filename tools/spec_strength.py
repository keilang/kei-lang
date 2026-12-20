#!/usr/bin/env python3
"""Roadmap V15: the strength of the contracts of the proved packages.

    python3 tools/spec_strength.py --kei target/kei --out docs/spec-strength.md \
        [--readme README.md --readme README.en.md] PKG...

runs `kei verify PKG --spec-check --json` for each package, writes a report
(the distribution of `spec_strength`, then every function with surviving
mutants and every warning) and, with --readme, rewrites the distribution
between the markers `<!-- spec-strength:begin -->` and
`<!-- spec-strength:end -->`. The exit status is 1 when a check failed:
contradictory `requires` (K0304), an `ensures` no result can meet (K0308) or a
package that could not be checked. Surviving mutants never fail the job: how
many there are depends on how the mutants are made, so a change in their
number is material for a person to read in the report's diff, as with
`kei review`.
"""

import argparse
import json
import os
import re
import subprocess
import sys

def strength(f):
    return f.get("spec_strength")


BUCKETS = [
    ("1.0", lambda f: strength(f) is not None and strength(f) >= 1.0),
    ("0.75-0.99", lambda f: strength(f) is not None and 0.75 <= strength(f) < 1.0),
    ("0.5-0.74", lambda f: strength(f) is not None and 0.5 <= strength(f) < 0.75),
    ("0-0.49", lambda f: strength(f) is not None and strength(f) < 0.5),
    ("undecided", lambda f: strength(f) is None and len(f.get("mutants", [])) > 0),
    ("no mutants", lambda f: strength(f) is None and len(f.get("mutants", [])) == 0),
]
FAILING = {"K0304", "K0308"}


def check(kei, pkg):
    p = subprocess.run([kei, "verify", pkg, "--spec-check", "--json"],
                       capture_output=True, text=True)
    try:
        return json.loads(p.stdout), p.returncode
    except json.JSONDecodeError:
        return None, p.returncode or 1


def table(rows):
    out = ["| package | functions | " + " | ".join(b for b, _ in BUCKETS) + " |",
           "|---|---:|" + "---:|" * len(BUCKETS)]
    total = [0] * (len(BUCKETS) + 1)
    for pkg, fns in rows:
        counts = [sum(1 for f in fns if test(f)) for _, test in BUCKETS]
        out.append(f"| `{pkg}` | {len(fns)} | " + " | ".join(map(str, counts)) + " |")
        total = [t + c for t, c in zip(total, [len(fns)] + counts)]
    out.append("| all | " + " | ".join(map(str, total)) + " |")
    return "\n".join(out)


def report(results):
    rows = [(pkg, d.get("functions", [])) for pkg, d in results if d]
    lines = [
        "# Contract strength",
        "",
        "Written by `tools/spec_strength.py` (weekly job `spec-strength.yml`); do not edit.",
        "`spec_strength` is the share of body mutants that break a proof, among those the",
        "prover decided (`kei verify --spec-check`, roadmap V15). `undecided`: the function",
        "has mutants but the prover decided none of them; `no mutants`: the function has no",
        "`ensures` (or is not proved, or is another instance of a generic function), so its",
        "body is not mutated. A surviving mutant may also behave exactly like the original",
        "(for example, a changed constant that only tunes performance).",
        "",
        table(rows),
        "",
        "## Surviving mutants",
        "",
    ]
    for pkg, fns in rows:
        for f in fns:
            sv = [m for m in f.get("mutants", []) if m.get("result") == "survived"]
            if sv:
                what = "; ".join(f"line {m['line']}: {m['what']}" for m in sv)
                lines.append(f"- `{pkg}` `{f['name']}` ({f.get('spec_strength')}): {what}")
    lines += ["", "## Other warnings", ""]
    for pkg, d in results:
        if d is None:
            lines.append(f"- `{pkg}`: the spec check did not run")
            continue
        for n in d.get("diagnostics", []):
            if n.get("code") != "K0306":
                lines.append(f"- `{pkg}` {n.get('code')}: {n.get('message')}")
    return "\n".join(lines) + "\n", table(rows)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kei", default="kei")
    ap.add_argument("--out", required=True)
    ap.add_argument("--readme", action="append", default=[])
    ap.add_argument("--json-dir", help="also keep each package's JSON report here")
    ap.add_argument("pkgs", nargs="+")
    a = ap.parse_args()
    results, failed = [], False
    for pkg in a.pkgs:
        d, code = check(a.kei, pkg)
        print(f"{pkg}: exit {code}", file=sys.stderr)
        results.append((pkg, d))
        if a.json_dir and d is not None:
            os.makedirs(a.json_dir, exist_ok=True)
            with open(os.path.join(a.json_dir, pkg.replace("/", "-") + ".json"), "w") as f:
                json.dump(d, f, indent=1)
        if d is None or any(n.get("code") in FAILING for n in d.get("diagnostics", [])):
            failed = True
    text, dist = report(results)
    with open(a.out, "w") as f:
        f.write(text)
    for path in a.readme:
        with open(path) as f:
            s = f.read()
        new = re.sub(r"(<!-- spec-strength:begin -->\n).*?(<!-- spec-strength:end -->)",
                     lambda m: m.group(1) + dist + "\n" + m.group(2), s, flags=re.S)
        with open(path, "w") as f:
            f.write(new)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
