#!/usr/bin/env python3
"""Roadmap V16: what CI proves is decided by the tree, not by a hand-written list.

    python3 tools/assurance.py --kei target/kei [--certs DIR] [--summary FILE] [PKG...]

Every directory under std/ and compiler/ that holds .kei files is a package
to certify with `kei cert PKG --strict`, unless tools/assurance-scope.txt
names it:

    PKG  via   REASON   its functions are proved where other packages import
                        them (a package with `extern fn`s cannot be checked on
                        its own); they must appear, proved, in those
                        certificates
    PKG  skip  REASON   not certified at all; the reason is printed

The job fails when a package has no certificate, when a certificate is not
`ok`, when a function in one is not proved, when a `via` function is
found unproved, or when tools/assurance-scope.txt names a package that does
not exist. The summary (Markdown, for the job summary) lists every
package with its functions and levels, and every exception with its reason.
With --certs, each certificate is kept as DIR/PKG.json (slashes as dashes)
and all of them as DIR/all.json, which `kei cert --diff` reads. Naming
packages checks only those (to try one locally; CI names none). --list
prints the packages to certify, for jobs that check the same set in other
ways (the weekly stability check).

--shard NAME --certs DIR writes DIR/NAME.json with the certificates and the
imported functions reported by verify. --collect DIR checks all the shards
against the checkout and runs the same policy and summary as an unsharded run.
--check-base FILE checks an all.json stream against the base checkout.
"""

import argparse
import glob
import json
import os
import re
import subprocess
import sys
from pathlib import Path

SCOPE = "tools/assurance-scope.txt"


def packages(root):
    out = []
    for top in ("std", "compiler"):
        for d in sorted(glob.glob(os.path.join(root, top, "*"))):
            if os.path.isdir(d) and glob.glob(os.path.join(d, "*.kei")):
                out.append(os.path.relpath(d, root))
    return out


def scope(root):
    rules = {}
    path = os.path.join(root, SCOPE)
    if not os.path.exists(path):
        return rules
    for n, line in enumerate(open(path), 1):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        parts = line.split(None, 2)
        if len(parts) < 3 or parts[1] not in ("via", "skip"):
            sys.exit(f"{SCOPE}:{n}: expected `PKG via|skip REASON`")
        rules[parts[0]] = (parts[1], parts[2])
    return rules


SHARDS = ("cli", "front", "compiler", "std")


def shard_for(pkg):
    if pkg == "compiler/cli":
        return "cli"
    if pkg in ("compiler/keifront", "compiler/verify"):
        return "front"
    return pkg.split("/")[0]


def certify(kei, root, pkg, problems):
    p = subprocess.run([kei, "cert", pkg, "--strict"], cwd=root,
                       capture_output=True, text=True)
    try:
        cert = json.loads(p.stdout)
    except ValueError:
        problems.append(f"`{pkg}`: no certificate (exit {p.returncode}); if it cannot be"
                        f" certified on its own, say why in {SCOPE}")
        print(p.stderr[-2000:], file=sys.stderr)
        return None, []
    if p.returncode:
        problems.append(f"`{pkg}`: cert exited with {p.returncode}")
    # Only this worker has the proofs written by cert --refresh. Keep the
    # qualified names and verdicts for the cross-package check in collect.
    v = subprocess.run([kei, "verify", pkg, "--json"], cwd=root,
                       capture_output=True, text=True)
    try:
        report = json.loads(v.stdout)
        if v.returncode or report["ok"] is not True:
            problems.append(f"`{pkg}`: verification failed")
        imported = [f for f in report["functions"] if split(f["name"])[0]]
    except (KeyError, TypeError, ValueError):
        problems.append(f"`{pkg}`: no verification report")
        print(v.stderr[-2000:], file=sys.stderr)
        imported = []
    return cert, imported


def collect(directory, expected):
    results = {}
    for name in SHARDS:
        with open(Path(directory) / (name + ".json")) as f:
            records = json.load(f)
        if not isinstance(records, list):
            sys.exit(f"{name}: expected a list of package results")
        for record in records:
            pkg = record["certificate"]["path"]
            if pkg in results or pkg not in expected or shard_for(pkg) != name:
                sys.exit(f"{name}: duplicate or unexpected package: {pkg}")
            imported = record["imported"]
            if not isinstance(imported, list) or any(
                    not (split(f["name"])[0] and f["kind"] and f["status"]) for f in imported):
                sys.exit(f"{pkg}: invalid imported proofs")
            results[pkg] = record["certificate"], imported
    if set(results) != expected:
        sys.exit("missing certificates: " + ", ".join(sorted(expected - set(results))))
    return results


def check_base(path, expected):
    # The producer writes one JSON object per line, in tree order. Check
    # coverage against *its* tree, including packages deleted by the PR.
    seen = set()
    with open(path) as f:
        for line in f:
            c = json.loads(line)
            pkg = c["path"]
            if (pkg in seen or pkg not in expected or c["ok"] is not True
                    or c["kei_cert_version"] != 1 or not isinstance(c["functions"], list)
                    or any(not proved(fn["level"]) for fn in c["functions"])):
                sys.exit(f"{pkg}: duplicate, unexpected or invalid base certificate")
            seen.add(pkg)
    if not seen or seen != expected:
        sys.exit("empty or incomplete base certificates: " + ", ".join(sorted(expected - seen)))


def proved(level):
    return level.startswith("proved")


def split(name):
    """("std/strings", "index") for "std/strings.index", ("", "f<Int>") for
    a function of the certified package itself."""
    head = name.split("<", 1)[0]
    if "." not in head:
        return "", name
    i = head.rindex(".")
    return name[:i], name[i + 1:]


def base(short):
    return short.split("<", 1)[0]


def declared(root, pkg):
    """The functions with a body declared in pkg's sources."""
    names = set()
    for f in glob.glob(os.path.join(root, pkg, "*.kei")):
        for line in open(f):
            m = re.match(r"(pub )?fn ([A-Za-z_][A-Za-z0-9_]*)", line)
            if m:
                names.add(m.group(2))
    return names


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kei", default="kei")
    ap.add_argument("--root", default=".")
    ap.add_argument("--certs")
    ap.add_argument("--summary")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--shard", choices=SHARDS)
    mode.add_argument("--collect", metavar="DIR")
    mode.add_argument("--check-base", metavar="FILE")
    mode.add_argument("--list", action="store_true",
                      help="print the packages to certify, one per line, and stop")
    ap.add_argument("only", nargs="*")
    a = ap.parse_args()
    if (a.shard or a.collect or a.check_base) and a.only:
        ap.error("shard, collect and check-base require the full package list")
    if a.shard and not a.certs:
        ap.error("--shard requires --certs")
    kei = os.path.abspath(a.kei) if os.sep in a.kei else a.kei
    rules = scope(a.root)
    pkgs = packages(a.root)
    if a.list:
        print("\n".join(p for p in pkgs if p not in rules))
        return
    problems, rows, all_certs, imported = [], [], [], []
    for name in rules:
        if name not in pkgs:
            problems.append(f"`{name}` is in {SCOPE} but is not a package")
    expected = set(pkgs) - set(rules)
    if a.check_base and problems:
        sys.exit("\n".join(problems))
    if a.collect and not expected:
        sys.exit("no packages to certify")
    try:
        if a.check_base:
            return check_base(a.check_base, expected)
        results = collect(a.collect, expected) if a.collect else {}
    except (OSError, KeyError, TypeError, ValueError) as e:
        sys.exit(f"cannot read certificates from {a.check_base or a.collect}: {e}")
    records = []
    if a.certs:
        os.makedirs(a.certs, exist_ok=True)
    for pkg in pkgs:
        if pkg in rules or (a.only and pkg not in a.only) or (a.shard and shard_for(pkg) != a.shard):
            continue
        c, imports = results[pkg] if a.collect else certify(kei, a.root, pkg, problems)
        if c is None:
            rows.append((pkg, None))
            continue
        if (c.get("path") != pkg or c.get("kei_cert_version") != 1
                or not isinstance(c.get("functions"), list)):
            sys.exit(f"{pkg}: invalid certificate")
        if c.get("ok") is not True:
            problems.append(f"`{pkg}`: the certificate is not ok")
        own = [f for f in c["functions"] if split(f["name"])[0] == ""]
        for f in own:
            if not proved(f.get("level", "")):
                problems.append(f"`{pkg}`: `{f['name']}` is {f.get('level')}")
        rows.append((pkg, own))
        imported.extend(imports)
        all_certs.append(c)
        if a.shard:
            records.append({"certificate": c, "imported": imports})
        elif a.certs:
            with open(os.path.join(a.certs, pkg.replace("/", "-") + ".json"), "w") as f:
                json.dump(c, f, indent=1)
        print(f"{pkg}: {len(own)} functions", file=sys.stderr)
    if a.shard:
        if problems:
            sys.exit("\n".join(problems))
        with open(Path(a.certs) / (a.shard + ".json"), "w") as f:
            json.dump(records, f)
        return
    # each declared function must be proved somewhere: in its own package's
    # certificate, or where a certified package imports it (generic
    # functions are proved per instance, and a `via` package only where it
    # is imported)
    def reached(pkg):
        seen = {}
        for f in imported:
            q, short = split(f["name"])
            if (q == pkg or q.endswith("/" + pkg)) and f.get("kind") == "function":
                b = base(short)
                seen[b] = seen.get(b, True) and f.get("status") == "proved"
        return seen

    via_rows, unreached = [], []
    for pkg, own in rows:
        if own is None:
            continue
        seen = reached(pkg)
        names = {base(f["name"]) for f in own} | set(seen)
        missing = sorted(declared(a.root, pkg) - names)
        if missing:
            unreached.append((pkg, missing))
    for pkg, (kind, why) in sorted(rules.items()):
        if kind != "via" or pkg not in pkgs or a.only:
            continue
        seen = reached(pkg)
        for short, good in sorted(seen.items()):
            if not good:
                problems.append(f"`{pkg}.{short}` is not proved where it is imported")
        missing = sorted(declared(a.root, pkg) - set(seen))
        via_rows.append((pkg, why, len(seen), missing))
    if a.certs:
        with open(os.path.join(a.certs, "all.json"), "w") as f:
            for c in all_certs:
                f.write(json.dumps(c) + "\n")
    out = ["## Assurance scope", ""]
    out.append("| package | functions | proved+tested | proved | other |")
    out.append("|---|---:|---:|---:|---:|")
    for pkg, own in rows:
        if own is None:
            out.append(f"| `{pkg}` | no certificate | | | |")
            continue
        pt = sum(1 for f in own if f.get("level") == "proved+tested")
        pr = sum(1 for f in own if f.get("level") == "proved")
        out.append(f"| `{pkg}` | {len(own)} | {pt} | {pr} | {len(own) - pt - pr} |")
    if via_rows:
        out += ["", "Proved through their importers:", ""]
        for pkg, why, n, missing in via_rows:
            line = f"- `{pkg}`: {n} functions proved where imported ({why})"
            if missing:
                line += "; not reached from any certified package: " + ", ".join(f"`{m}`" for m in missing)
            out.append(line)
    if unreached and not a.only:
        out += ["", "Declared but in no certificate (generic functions with no instance):", ""]
        out += [f"- `{p}`: " + ", ".join(f"`{m}`" for m in ms) for p, ms in unreached]
    skips = [(p, w) for p, (k, w) in sorted(rules.items()) if k == "skip"]
    if skips:
        out += ["", "Not certified:", ""]
        out += [f"- `{p}`: {w}" for p, w in skips]
    if problems:
        out += ["", "Failures:", ""] + [f"- {x}" for x in problems]
    text = "\n".join(out) + "\n"
    if a.summary:
        with open(a.summary, "a") as f:
            f.write(text)
    print(text)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
