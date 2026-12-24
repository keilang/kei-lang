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
    PKG  add   REASON   a package elsewhere that is certified as well: it
                        calls the generic functions of std/, which are proved
                        for the types that a program uses them with
    PKG  skip  REASON   not certified at all; the reason is printed

The job fails when a package has no certificate, when a certificate is not
`ok`, when a function in one is not proved, when a function is proved in no
certificate at all (a generic function that nothing calls), when a `via`
function is found unproved, when no certificate says that an `extern fn` was
tested (roadmap V27), or when tools/assurance-scope.txt names a package
that does not exist. The summary (Markdown, for the job summary) lists every
package with its functions and levels, and every exception with its reason.
With --certs, each certificate is kept as DIR/PKG.json (slashes as dashes)
and all of them as DIR/all.json, which `kei cert --diff` reads. Naming
packages checks only those (to try one locally; CI names none). --list
prints the packages to certify, for jobs that check the same set in other
ways (the weekly stability check).

--shard NAME --certs DIR writes DIR/NAME.json with the certificates and the
imported functions reported by verify. --collect DIR checks all the shards
against the checkout, and that the same kei made them (--kei), and runs the
same policy and summary as an unsharded run. --check-base FILE checks an
all.json stream against the base checkout.

--changed BASE --certs DIR certifies what `kei review` needs besides the
assurance scope: the packages outside it (test programs, examples, packages
with `extern fn`s) that differ from the checkout BASE, in both trees. It
writes DIR/changed-head.json and DIR/changed-base.json, one certificate on
each line; a package that does not load has none.
"""

import argparse
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

SCOPE = "tools/assurance-scope.txt"


def certified(root):
    """The packages of the assurance scope."""
    rules = scope(root)
    return [p for p in packages(root) if rules.get(p, ("add",))[0] == "add"]


def packages(root):
    out = []
    for top in ("std", "compiler"):
        for d in sorted(glob.glob(os.path.join(root, top, "*"))):
            if os.path.isdir(d) and glob.glob(os.path.join(d, "*.kei")):
                out.append(os.path.relpath(d, root))
    out += [p for p, (kind, _) in sorted(scope(root).items())
            if kind == "add" and glob.glob(os.path.join(root, p, "*.kei"))]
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
        if len(parts) < 3 or parts[1] not in ("via", "add", "skip"):
            sys.exit(f"{SCOPE}:{n}: expected `PKG via|add|skip REASON`")
        rules[parts[0]] = (parts[1], parts[2])
    return rules


SHARDS = ("cli", "compiler", "std")


def shard_for(pkg):
    # packages that share most of their functions are proved together
    # (compiler/keifront is compiler/cli and a main function)
    if pkg in ("compiler/cli", "compiler/keifront"):
        return "cli"
    # the C generator goes with std, which leaves the shards about as long
    # as each other, and so do the packages outside std/ and compiler/
    if not pkg.startswith("compiler/") or pkg in ("compiler/gen", "compiler/genrt", "compiler/keic", "compiler/keigen"):
        return "std"
    return pkg.split("/")[0]


def documents(text):
    """The JSON values that a command printed one after another."""
    decoder, out, at = json.JSONDecoder(), [], 0
    while text[at:].strip():
        at += len(text[at:]) - len(text[at:].lstrip())
        value, at = decoder.raw_decode(text, at)
        out.append(value)
    return out


def certify(kei, root, pkgs, problems):
    """For each package, its certificate and the imported functions that
    `kei verify` reports. The packages go to one command, which proves a
    function that several of them share once."""
    p = subprocess.run([kei, "cert", *pkgs, "--strict"], cwd=root,
                       capture_output=True, text=True)
    certs = {}
    try:
        for c in documents(p.stdout):
            certs[c["path"]] = c
    except (KeyError, TypeError, ValueError):
        problems.append("`kei cert` printed something other than certificates")
    for pkg in pkgs:
        if pkg not in certs:
            problems.append(f"`{pkg}`: no certificate; if it cannot be"
                            f" certified on its own, say why in {SCOPE}")
    if p.returncode and all(c.get("ok") is True for c in certs.values()) and len(certs) == len(pkgs):
        problems.append(f"`kei cert` exited with {p.returncode}")
    if p.returncode:
        print(p.stderr[-4000:], file=sys.stderr)
    # Only this worker has the proofs written by cert --refresh. Keep the
    # qualified names and verdicts for the cross-package check in collect.
    v = subprocess.run([kei, "verify", *pkgs, "--json"], cwd=root,
                       capture_output=True, text=True)
    imported = {pkg: [] for pkg in pkgs}
    try:
        reports = documents(v.stdout)
        if len(reports) != len(pkgs):
            raise ValueError
        for pkg, report in zip(pkgs, reports):
            if report["ok"] is not True:
                problems.append(f"`{pkg}`: verification failed")
            imported[pkg] = [f for f in report["functions"] if split(f["name"])[0]]
        if v.returncode and all(r["ok"] is True for r in reports):
            problems.append(f"`kei verify` exited with {v.returncode}")
    except (KeyError, TypeError, ValueError):
        problems.append("no verification report")
        print(v.stderr[-4000:], file=sys.stderr)
    return {pkg: (certs.get(pkg), imported[pkg]) for pkg in pkgs}


def digest(kei):
    with open(kei, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def collect(kei, directory, expected):
    # each shard builds its own kei from the seed, the same bytes everywhere
    results, ours = {}, digest(kei)
    for name in SHARDS:
        with open(Path(directory) / (name + ".json")) as f:
            part = json.load(f)
        if part["kei"] != ours:
            sys.exit(f"{name}: made by another kei: {part['kei']}, not {ours}")
        if not isinstance(part["packages"], list):
            sys.exit(f"{name}: expected a list of package results")
        for record in part["packages"]:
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


def certify_changed(kei, root, base, out):
    """Writes the certificates of the changed packages outside the assurance
    scope, those of the tree at root and those of the one at base."""
    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=base, check=True,
                            capture_output=True, text=True).stdout.strip()
    changed = subprocess.run([kei, "review", "--packages", "--base", commit], cwd=root,
                             check=True, capture_output=True, text=True).stdout.splitlines()
    runs = []
    for name, tree in (("head", root), ("base", base)):
        todo = [p for p in changed if p not in certified(tree) and os.path.exists(os.path.join(tree, p))]
        print(f"{name}: {', '.join(todo) or 'nothing to certify'}", file=sys.stderr)
        # as `kei review` would: with the same kei, and whatever the
        # certificate says (test programs may be meant to fail)
        runs.append((name, todo and subprocess.Popen([kei, "cert", *todo], cwd=tree, stdout=subprocess.PIPE,
                                                     stderr=subprocess.DEVNULL, text=True)))
    os.makedirs(out, exist_ok=True)
    for name, p in runs:
        with open(Path(out) / f"changed-{name}.json", "w") as f:
            for c in documents(p.communicate()[0]) if p else []:
                if c.get("kei_cert_version") == 1:
                    f.write(json.dumps(c) + "\n")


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


def declared(root, pkg, what="fn"):
    """The functions with a body (or, for "extern fn", without one) declared
    in pkg's sources."""
    names = set()
    for f in glob.glob(os.path.join(root, pkg, "*.kei")):
        for line in open(f):
            m = re.match(rf"(pub )?{what} ([A-Za-z_][A-Za-z0-9_]*)", line)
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
    mode.add_argument("--changed", metavar="BASE")
    mode.add_argument("--list", action="store_true",
                      help="print the packages to certify, one per line, and stop")
    ap.add_argument("only", nargs="*")
    a = ap.parse_args()
    if (a.shard or a.collect or a.check_base or a.changed) and a.only:
        ap.error("shard, collect, check-base and changed require the full package list")
    if (a.shard or a.changed) and not a.certs:
        ap.error("--shard and --changed require --certs")
    kei = os.path.abspath(a.kei) if os.sep in a.kei else shutil.which(a.kei) or a.kei
    if a.list:
        print("\n".join(certified(a.root)))
        return
    if a.changed:
        return certify_changed(kei, a.root, a.changed, a.certs)
    rules = scope(a.root)
    pkgs = packages(a.root)
    problems, rows, all_certs, imported = [], [], [], []
    for name in rules:
        if name not in pkgs:
            problems.append(f"`{name}` is in {SCOPE} but is not a package")
    expected = set(certified(a.root))
    if a.check_base and problems:
        sys.exit("\n".join(problems))
    if a.collect and not expected:
        sys.exit("no packages to certify")
    try:
        if a.check_base:
            return check_base(a.check_base, expected)
        results = collect(kei, a.collect, expected) if a.collect else {}
    except (OSError, KeyError, TypeError, ValueError) as e:
        sys.exit(f"cannot read certificates from {a.check_base or a.collect}: {e}")
    todo = [pkg for pkg in pkgs if pkg in expected and (not a.only or pkg in a.only)
            and (not a.shard or shard_for(pkg) == a.shard)]
    if todo and not a.collect:
        results = certify(kei, a.root, todo, problems)
    records = []
    if a.certs:
        os.makedirs(a.certs, exist_ok=True)
    for pkg in todo:
        c, imports = results[pkg]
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
            json.dump({"kei": digest(kei), "packages": records}, f)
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

    def unproved(pkg, missing):
        if missing and not a.only:
            problems.append(f"`{pkg}`: proved in no certificate: " + ", ".join(f"`{m}`" for m in missing)
                            + "; call them in a package that is certified, such as tests/instances")

    def tested(pkg):
        """The externs of pkg that every certificate naming them says were
        tested."""
        seen = {}
        for c in all_certs:
            for x in c.get("trusted_externs", []):
                q, short = split(x["name"])
                if q == pkg or q.endswith("/" + pkg):
                    seen[short] = seen.get(short, True) and x["evidence"].startswith("tested(")
        return {x for x, good in seen.items() if good}

    for pkg in pkgs if not a.only else []:
        missing = sorted(declared(a.root, pkg, "extern fn") - tested(pkg))
        if missing:
            problems.append(f"`{pkg}`: no certificate says that these externs were tested: "
                            + ", ".join(f"`{m}`" for m in missing) + "; see tests/externs")
    via_rows = []
    for pkg, own in rows:
        if own is None:
            continue
        seen = reached(pkg)
        names = {base(f["name"]) for f in own} | set(seen)
        unproved(pkg, sorted(declared(a.root, pkg) - names))
    for pkg, (kind, why) in sorted(rules.items()):
        if kind != "via" or pkg not in pkgs or a.only:
            continue
        seen = reached(pkg)
        for short, good in sorted(seen.items()):
            if not good:
                problems.append(f"`{pkg}.{short}` is not proved where it is imported")
        missing = sorted(declared(a.root, pkg) - set(seen))
        unproved(pkg, missing)
        via_rows.append((pkg, why, len(seen)))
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
        out += [f"- `{pkg}`: {n} functions proved where imported ({why})" for pkg, why, n in via_rows]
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
