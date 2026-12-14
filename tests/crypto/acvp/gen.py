#!/usr/bin/env python3
"""Writes tests/crypto/acvp/data/*.txt from the NIST ACVP-Server test vectors
(https://github.com/usnistgov/ACVP-Server, gen-val/json-files), one test per
line, for tests/crypto/acvp/tool. Usage:

    python3 tests/crypto/acvp/gen.py <ACVP-Server checkout> <commit>

Every case of the interfaces std/crypto offers is kept:
- ML-DSA (FIPS 204): all key generation cases; signing and verification
  with the pure, external interface (message and context). The pre-hash,
  internal and external-mu interfaces are not offered by std/crypto.
- ML-KEM (FIPS 203): key generation, encapsulation, decapsulation and the
  encapsulation key check for ML-KEM-768 and -1024 (std/crypto offers no
  ML-KEM-512 and no separate decapsulation key check).

Fields are hex, "-" for an empty string. Large expected outputs (keys,
signatures, ciphertexts) are stored as their SHA3-256 digests.
"""
import hashlib
import json
import os
import sys

src, commit = sys.argv[1], sys.argv[2]
out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")


def load(name):
    with open(os.path.join(src, "gen-val", "json-files", name, "internalProjection.json")) as f:
        return json.load(f)["testGroups"]


def h(x):
    return hashlib.sha3_256(bytes.fromhex(x)).hexdigest()


def e(x):
    return x.lower() if x else "-"


def level(s):
    return s.rsplit("-", 1)[1]


def write(name, lines):
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(f"# NIST ACVP-Server {commit}, written by gen.py; do not edit\n")
        f.write("".join(l + "\n" for l in lines))


os.makedirs(out_dir, exist_ok=True)

lines = []
for g in load("ML-DSA-keyGen-FIPS204"):
    for t in g["tests"]:
        lines.append(f"mldsa-keygen {t['tcId']} {level(g['parameterSet'])} {e(t['seed'])} {h(t['pk'])} {h(t['sk'])}")
write("mldsa-keygen.txt", lines)

lines = []
for g in load("ML-DSA-sigGen-FIPS204"):
    if g["signatureInterface"] != "external" or g["preHash"] != "pure":
        continue
    for t in g["tests"]:
        rnd = t["rnd"] if not g["deterministic"] else "00" * 32
        lines.append(f"mldsa-sign {t['tcId']} {level(g['parameterSet'])} {e(t['sk'])} {e(t['message'])} {e(t['context'])} {e(rnd)} {h(t['signature'])}")
write("mldsa-sign.txt", lines)

lines = []
for g in load("ML-DSA-sigVer-FIPS204"):
    if g["signatureInterface"] != "external" or g["preHash"] != "pure":
        continue
    for t in g["tests"]:
        ok = "1" if t["testPassed"] else "0"
        lines.append(f"mldsa-verify {t['tcId']} {level(g['parameterSet'])} {e(t['pk'])} {e(t['message'])} {e(t['context'])} {e(t['signature'])} {ok}")
write("mldsa-verify.txt", lines)

lines = []
for g in load("ML-KEM-keyGen-FIPS203"):
    if g["parameterSet"] == "ML-KEM-512":
        continue
    for t in g["tests"]:
        lines.append(f"mlkem-keygen {t['tcId']} {level(g['parameterSet'])} {e(t['d'] + t['z'])} {h(t['ek'])} {h(t['dk'])}")
for g in load("ML-KEM-encapDecap-FIPS203"):
    if g["parameterSet"] == "ML-KEM-512":
        continue
    lv = level(g["parameterSet"])
    for t in g["tests"]:
        if g["function"] == "encapsulation":
            lines.append(f"mlkem-encaps {t['tcId']} {lv} {e(t['ek'])} {e(t['m'])} {h(t['c'])} {e(t['k'])}")
        elif g["function"] == "decapsulation":
            lines.append(f"mlkem-decaps {t['tcId']} {lv} {e(t['dk'])} {e(t['c'])} {e(t['k'])}")
        elif g["function"] == "encapsulationKeyCheck":
            ok = "1" if t["testPassed"] else "0"
            lines.append(f"mlkem-ekcheck {t['tcId']} {lv} {e(t['ek'])} {ok}")
write("mlkem.txt", lines)
