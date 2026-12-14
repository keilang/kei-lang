#!/usr/bin/env python3
"""Builds runtime/mldsa/mldsa.c: the portable C of mldsa-native (ML-DSA,
FIPS 204) for ML-DSA-44, -65 and -87, with its local headers inlined, as one
C file that `kei` appends to programs that call the ML-DSA functions of
std/crypto.

Usage: python3 tools/mldsa/amalgamate.py <mldsa-native checkout> <tag>

mldsa-native's own single-unit build (mldsa/mldsa_native.c) is included three
times, once per parameter set, the way its examples/monolithic_build_multilevel
does: the first copy keeps the level-independent code (FIPS 202, the
constant-time helpers), the other two leave it out, and the headers of each
level are #undef-ed between copies.

Which include directives to expand is decided by the C preprocessor itself:
the script runs `gcc -E` on that same three-copy unit and reads the line
markers, which say at which `#include` (file and line) the preprocessor
entered which file. Exactly those directives are expanded, in that order; any
other `#include "..."` (one in an #if that is off, or one of a header whose
guard is already defined) is dropped, since the preprocessor would read
nothing from it. So the generated file preprocesses to the same tokens as the
upstream build with the configuration below. The native (assembly and
intrinsics) backends are never entered with this configuration and are not
bundled. Comments and blank lines are stripped; the CBMC contracts
(`__contract__`) stay.
"""
import os
import re
import subprocess
import sys
import tempfile

root, tag = sys.argv[1], sys.argv[2]
base = os.path.realpath(os.path.join(root, "mldsa"))

CONFIG = """#define MLD_CONFIG_NAMESPACE_PREFIX kei_mldsa
#define MLD_CONFIG_NO_RANDOMIZED_API
#define MLD_CONFIG_EXTERNAL_API_QUALIFIER static
#define MLD_CONFIG_INTERNAL_API_QUALIFIER static
#define MLD_CONFIG_MULTILEVEL_BUILD
"""
LEVELS = [
    ("44", ["MLD_CONFIG_MULTILEVEL_WITH_SHARED", "MLD_CONFIG_MONOBUILD_KEEP_SHARED_HEADERS"]),
    ("65", ["MLD_CONFIG_MULTILEVEL_NO_SHARED", "MLD_CONFIG_MONOBUILD_KEEP_SHARED_HEADERS"]),
    ("87", ["MLD_CONFIG_MULTILEVEL_NO_SHARED"]),
]


def copy_open(level, flags):
    s = f"/* ======== ML-DSA-{level} */\n"
    s += "".join(f"#define {f}\n" for f in flags)
    return s + f"#define MLD_CONFIG_PARAMETER_SET {level}\n"


def copy_close(flags):
    s = "#undef MLD_CONFIG_PARAMETER_SET\n"
    s += "".join(f"#undef {f}\n" for f in flags)
    # mldsa_native.h is the public header, outside the per-level #undef list.
    return s + "#undef MLD_H\n"


def preprocess(text, *flags):
    with tempfile.TemporaryDirectory() as d:
        unit = os.path.join(d, "unit.c")
        with open(unit, "w", encoding="utf-8") as f:
            f.write(text)
        r = subprocess.run(["gcc", "-E", *flags, "-I", base, "-I", os.path.join(base, "src"), unit],
                           check=True, capture_output=True, text=True)
    return r.stdout


UPSTREAM = CONFIG + "".join(
    copy_open(level, flags) + f'#include "{base}/mldsa_native.c"\n' + copy_close(flags)
    for level, flags in LEVELS)


def entered_includes():
    """The (including file, line of the #include, included file) of every
    file the preprocessor enters inside the mldsa-native tree, in order."""
    r_stdout = preprocess(UPSTREAM)
    marker = re.compile(r'^# (\d+) "([^"]+)"((?: \d)*)$')
    events, stack = [], []   # stack entries: [file, index of its event or None]
    for line in r_stdout.splitlines():
        m = marker.match(line)
        if not m:
            continue
        num, name, flags = int(m.group(1)), m.group(2), m.group(3).split()
        path = name if name.startswith("<") else os.path.realpath(name)
        if "1" in flags:
            parent = stack[-1][0] if stack else None
            idx = None
            if path.startswith(base + os.sep):
                idx = len(events)
                events.append([parent, None, path])
            stack.append([path, idx])
        elif "2" in flags:
            done = stack.pop()
            if done[1] is not None:
                # Back in the parent, at the line after the #include.
                events[done[1]][1] = num - 1
        elif not stack:
            stack.append([path, None])
    return [tuple(e) for e in events]


def strip_comments(src):
    """Removes C comments, keeping string and character literals and the
    line count (a comment that spans lines leaves its line breaks)."""
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        if c in "\"'":
            j = i + 1
            while j < n and src[j] != c:
                j += 2 if src[j] == "\\" else 1
            out.append(src[i:j + 1])
            i = j + 1
        elif src.startswith("/*", i):
            j = src.index("*/", i + 2)
            out.append(" " + "\n" * src.count("\n", i, j))
            i = j + 2
        elif src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
        else:
            out.append(c)
            i += 1
    return "".join(out).split("\n")


inc = re.compile(r'^\s*#\s*include\s+(.+?)\s*$')
events = entered_includes()
pos = 0
out = []


def emit(path):
    global pos
    out.append(f"/* ---- {os.path.relpath(path, base)} */\n")
    with open(path, encoding="utf-8") as f:
        lines = strip_comments(f.read())
    for no, line in enumerate(lines, 1):
        m = inc.match(line)
        if not m:
            if line.strip():
                out.append(line.rstrip() + "\n")
            continue
        if m.group(1).startswith("<"):
            out.append(line.rstrip() + "\n")
        elif pos < len(events) and events[pos][:2] == (path, no):
            child = events[pos][2]
            pos += 1
            emit(child)
        # Otherwise the preprocessor entered nothing here: drop the line.


out.append(CONFIG)
for level, flags in LEVELS:
    out.append(copy_open(level, flags))
    assert events[pos][2] == os.path.join(base, "mldsa_native.c"), events[pos]
    pos += 1
    emit(os.path.join(base, "mldsa_native.c"))
    out.append(copy_close(flags))
if pos != len(events):
    raise SystemExit(f"includes left unmatched from {events[pos]}")

header = f"""/* Generated by tools/mldsa/amalgamate.py from mldsa-native
   (https://github.com/pq-code-package/mldsa-native) {tag}; do not edit.
   Copyright (c) The mldsa-native project authors
   Copyright (c) The mlkem-native project authors
   SPDX-License-Identifier: Apache-2.0 OR ISC OR MIT (see runtime/mldsa/LICENSE).
   The portable C is proved free of undefined behaviour (memory safety, no
   integer overflow, the bounds of every coefficient) with CBMC, against the
   __contract__ annotations kept below, and checked against the NIST ACVP
   vectors for ML-DSA by its authors. Only the portable C is bundled; the
   deterministic API is used, so randomness comes from the Kei caller.
   Comments were stripped; read the upstream source for them. */
"""
# The generated file must preprocess to the same tokens as the upstream unit.
if preprocess(UPSTREAM, "-P").split() != preprocess("".join(out), "-P").split():
    raise SystemExit("the amalgamation does not preprocess like the upstream build")
os.makedirs("runtime/mldsa", exist_ok=True)
with open("runtime/mldsa/mldsa.c", "w", encoding="utf-8") as f:
    f.write(header + "".join(out))
