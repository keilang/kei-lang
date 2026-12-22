#!/usr/bin/env python3
"""Make a release archive of kei with its solver and C compiler (roadmap D5,
ADR 0051) and its software bill of materials (roadmap R4, ADR 0074).

    python3 tools/package.py TARGET VERSION KEI_BINARY OUTDIR

writes OUTDIR/kei-VERSION-TARGET.tar.gz, its .sha256 and
kei-VERSION-TARGET.spdx.json. The archive holds

    kei-VERSION-TARGET/
        bin/kei
        libexec/kei/z3          Z3, the solver
        libexec/kei/zig/        Zig, the C compiler and linker (zig + lib/)
        licenses/               the licenses of Z3 and Zig
        README.md, README.en.md, LICENSE-MIT, LICENSE-APACHE, CHANGELOG.md

`kei` finds the tools beside itself (compiler/cli/driver.kei `bundled`). Z3 and Zig
come from their Python wheels on PyPI, which are built for each platform;
every download is checked against the SHA-256 that PyPI publishes, and the
versions are pinned here.

The archive is reproducible: the same commit and the same kei binary give the
same bytes. Every entry has the time SOURCE_DATE_EPOCH (else the time of the
last commit), owner 0, a mode of 755 or 644, and entries come in sorted order;
the gzip header has no name and no time. KEI_PACKAGE_CACHE names a folder that
keeps the downloads, so a second build needs no network (tools/reproduce.sh).
KEI_PACKAGE_LEVEL is the level of gzip, 9 (the smallest archive) if not set:
level 1 takes a quarter of the time, for an archive that is only checked.

The SBOM is an SPDX 2.3 document: kei at its commit, the archive, the files
that run (kei, z3, zig) with their checksums, Z3 and Zig with the wheels they
came from, and the vendored cryptography in kei's runtime (runtime/hacl,
runtime/libcrux, runtime/mldsa) at the versions their headers name.
"""

import hashlib
import gzip
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.request
import zipfile

REPO = "keilang/kei-lang"

Z3 = "5.5.0.0"
ZIG = "0.17.1"
Z3_LICENSE = (
    "https://raw.githubusercontent.com/Z3Prover/z3/z3-5.5.0/LICENSE.txt",
    "e617cad2ab9347e3129c2b171e87909332174e17961c5c3412d0799469111337",
)

# wheel platform tag (a prefix of the file name's tag) for each release target
PLATFORMS = {
    "x86_64-unknown-linux-musl": ("manylinux_2_27_x86_64", "manylinux_2_12_x86_64"),
    "aarch64-unknown-linux-musl": ("manylinux_2_38_aarch64", "manylinux_2_17_aarch64"),
    "aarch64-apple-darwin": ("macosx_13_0_arm64", "macosx_13_0_arm64"),
    "x86_64-apple-darwin": ("macosx_13_0_x86_64", "macosx_13_0_x86_64"),
}


def download(url):
    """The body at url; a dropped connection is tried again, up to 4 times."""
    for attempt in range(4):
        try:
            with urllib.request.urlopen(url, timeout=120) as r:
                return r.read()
        except OSError as e:
            if attempt == 3:
                raise
            print(f"package.py: {url}: {e}; trying again", file=sys.stderr)
            time.sleep(2 ** (attempt + 1))


def fetch(url, sha256):
    """The body at url, which must have the SHA-256; kept in KEI_PACKAGE_CACHE."""
    cache = os.environ.get("KEI_PACKAGE_CACHE")
    kept = os.path.join(cache, sha256) if cache else None
    if kept and os.path.exists(kept):
        data = open(kept, "rb").read()
    else:
        data = download(url)
    got = hashlib.sha256(data).hexdigest()
    if got != sha256:
        sys.exit(f"package.py: {url}: SHA-256 {got} is not the expected {sha256}")
    if kept and not os.path.exists(kept):
        os.makedirs(cache, exist_ok=True)
        with open(kept + ".part", "wb") as f:
            f.write(data)
        os.replace(kept + ".part", kept)
    return data


def wheel(project, version, platform):
    """The project's wheel for the platform, checked: (zip, file name, url, SHA-256)."""
    cache = os.environ.get("KEI_PACKAGE_CACHE")
    index = os.path.join(cache, f"{project}-{version}.json") if cache else None
    if index and os.path.exists(index):
        meta = open(index, "rb").read()
    else:
        meta = download(f"https://pypi.org/pypi/{project}/{version}/json")
        if index:
            os.makedirs(cache, exist_ok=True)
            with open(index, "wb") as f:
                f.write(meta)
    for f in json.loads(meta)["urls"]:
        name = f["filename"]
        if name.endswith(".whl") and f"-py3-none-{platform}" in name:
            sha = f["digests"]["sha256"]
            data = fetch(f["url"], sha)
            print(f"package.py: {name} ({len(data) // 1000000} MB, SHA-256 checked)")
            return zipfile.ZipFile(io.BytesIO(data)), name, f["url"], sha
    sys.exit(f"package.py: no {project} {version} wheel for {platform}")


def extract(zf, member, dest):
    """One file of a wheel, keeping its executable bit."""
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with zf.open(member) as src, open(dest, "wb") as out:
        shutil.copyfileobj(src, out)
    mode = (zf.getinfo(member).external_attr >> 16) & 0o777
    os.chmod(dest, mode or 0o644)


def epoch():
    """SOURCE_DATE_EPOCH, else the time of the last commit."""
    if os.environ.get("SOURCE_DATE_EPOCH"):
        return int(os.environ["SOURCE_DATE_EPOCH"])
    return int(subprocess.check_output(["git", "log", "-1", "--format=%ct"], text=True).strip())


def commit():
    """The commit the archive is built from."""
    return os.environ.get("KEI_COMMIT") or subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()


def archive_tree(root, name, path, mtime):
    """root as a tar.gz at path whose bytes depend only on the files' contents
    and executable bits."""
    level = int(os.environ.get("KEI_PACKAGE_LEVEL", "9"))
    with open(path, "wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=level) as gz, \
            tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as t:

        def add(rel):
            full = os.path.join(root, rel) if rel else root
            info = tarfile.TarInfo(f"{name}/{rel}" if rel else name)
            info.mtime = mtime
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            if os.path.islink(full):
                sys.exit(f"package.py: {full}: links are not packaged")
            if os.path.isdir(full):
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                t.addfile(info)
                for entry in sorted(os.listdir(full)):
                    add(f"{rel}/{entry}" if rel else entry)
            else:
                info.size = os.path.getsize(full)
                info.mode = 0o755 if os.stat(full).st_mode & 0o100 else 0o644
                with open(full, "rb") as f:
                    t.addfile(info, f)

        add("")


def file_digests(path):
    """The SHA-1 and SHA-256 of a file, as SPDX checksums."""
    data = open(path, "rb").read()
    return [
        {"algorithm": "SHA1", "checksumValue": hashlib.sha1(data).hexdigest()},
        {"algorithm": "SHA256", "checksumValue": hashlib.sha256(data).hexdigest()},
    ]


def vendored():
    """The cryptography compiled into kei's runtime: (id, name, version, origin, license)."""
    def header(path, pattern):
        m = re.search(pattern, open(path).read(4000))
        if not m:
            sys.exit(f"package.py: {path} does not name its version")
        return m.group(1)

    return [
        ("hacl", "HACL*", header("runtime/hacl/hacl.c", r"commit ([0-9a-f]{40})"),
         "git+https://github.com/hacl-star/hacl-star", "MIT"),
        ("libcrux", "libcrux-ml-kem", header("runtime/libcrux/mlkem.c", r"commit ([0-9a-f]{40})"),
         "git+https://github.com/cryspen/libcrux", "Apache-2.0"),
        ("mldsa-native", "mldsa-native", header("runtime/mldsa/mldsa.c", r"\) (v[0-9.]+);"),
         "git+https://github.com/pq-code-package/mldsa-native", "Apache-2.0 OR ISC OR MIT"),
    ]


def sbom(target, version, name, root, archive, wheels, mtime):
    """The SPDX 2.3 document for the archive (root is its unpacked tree)."""
    rev = commit()
    created = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(mtime))
    files = []
    for fid, rel in [("kei", "bin/kei"), ("z3", "libexec/kei/z3"), ("zig", "libexec/kei/zig/zig")]:
        files.append({
            "SPDXID": f"SPDXRef-File-{fid}",
            "fileName": f"./{rel}",
            "checksums": file_digests(os.path.join(root, rel)),
            "licenseConcluded": "NOASSERTION",
            "copyrightText": "NOASSERTION",
            "comment": f"{rel} in {os.path.basename(archive)}",
        })
    packages = [{
        "SPDXID": "SPDXRef-Package-archive",
        "name": name,
        "versionInfo": version.lstrip("v"),
        "packageFileName": os.path.basename(archive),
        "downloadLocation": f"https://github.com/{REPO}/releases/download/{version}/{os.path.basename(archive)}",
        "checksums": [{"algorithm": "SHA256", "checksumValue": hashlib.sha256(open(archive, "rb").read()).hexdigest()}],
        "filesAnalyzed": False,
        "primaryPackagePurpose": "ARCHIVE",
        "licenseConcluded": "NOASSERTION",
        "licenseDeclared": "NOASSERTION",
        "copyrightText": "NOASSERTION",
        "comment": f"kei for {target} with the Z3 and Zig it runs",
    }, {
        "SPDXID": "SPDXRef-Package-kei",
        "name": "kei",
        "versionInfo": version.lstrip("v"),
        "downloadLocation": f"git+https://github.com/{REPO}@{rev}",
        "sourceInfo": f"built from commit {rev} with tools/bootstrap.sh",
        "filesAnalyzed": False,
        "primaryPackagePurpose": "APPLICATION",
        "licenseConcluded": "MIT OR Apache-2.0",
        "licenseDeclared": "MIT OR Apache-2.0",
        "copyrightText": "NOASSERTION",
        "externalRefs": [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl",
                          "referenceLocator": f"pkg:github/{REPO}@{version}"}],
    }]
    licenses = {"z3-solver": "MIT", "ziglang": "MIT"}
    for project, (wname, url, sha, ver) in wheels.items():
        packages.append({
            "SPDXID": f"SPDXRef-Package-{project}",
            "name": project,
            "versionInfo": ver,
            "packageFileName": wname,
            "downloadLocation": url,
            "checksums": [{"algorithm": "SHA256", "checksumValue": sha}],
            "filesAnalyzed": False,
            "primaryPackagePurpose": "APPLICATION",
            "licenseConcluded": licenses[project],
            "licenseDeclared": licenses[project],
            "copyrightText": "NOASSERTION",
            "externalRefs": [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl",
                              "referenceLocator": f"pkg:pypi/{project}@{ver}"}],
        })
    for vid, vname, ver, origin, lic in vendored():
        packages.append({
            "SPDXID": f"SPDXRef-Package-{vid}",
            "name": vname,
            "versionInfo": ver,
            "downloadLocation": f"{origin}@{ver}",
            "filesAnalyzed": False,
            "primaryPackagePurpose": "SOURCE",
            "licenseConcluded": lic,
            "licenseDeclared": lic,
            "copyrightText": "NOASSERTION",
            "comment": "compiled into kei's runtime, and so into programs that use std/crypto",
        })
    rels = [{"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES",
             "relatedSpdxElement": "SPDXRef-Package-archive"}]
    for other in ["SPDXRef-Package-kei", "SPDXRef-Package-z3-solver", "SPDXRef-Package-ziglang"]:
        rels.append({"spdxElementId": "SPDXRef-Package-archive", "relationshipType": "CONTAINS", "relatedSpdxElement": other})
    rels.append({"spdxElementId": "SPDXRef-File-kei", "relationshipType": "GENERATED_FROM", "relatedSpdxElement": "SPDXRef-Package-kei"})
    rels.append({"spdxElementId": "SPDXRef-File-z3", "relationshipType": "GENERATED_FROM", "relatedSpdxElement": "SPDXRef-Package-z3-solver"})
    rels.append({"spdxElementId": "SPDXRef-File-zig", "relationshipType": "GENERATED_FROM", "relatedSpdxElement": "SPDXRef-Package-ziglang"})
    for vid, *_ in vendored():
        rels.append({"spdxElementId": "SPDXRef-Package-kei", "relationshipType": "CONTAINS", "relatedSpdxElement": f"SPDXRef-Package-{vid}"})
    return {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": name,
        "documentNamespace": f"https://github.com/{REPO}/releases/download/{version}/{name}.spdx.json",
        "creationInfo": {"created": created, "creators": ["Tool: kei-lang tools/package.py"]},
        "packages": packages,
        "files": files,
        "relationships": rels,
    }


def main():
    if len(sys.argv) != 5 or sys.argv[1] not in PLATFORMS:
        sys.exit(f"usage: package.py TARGET VERSION KEI_BINARY OUTDIR (TARGET: {', '.join(PLATFORMS)})")
    target, version, kei, outdir = sys.argv[1:]
    z3_platform, zig_platform = PLATFORMS[target]
    mtime = epoch()
    name = f"kei-{version}-{target}"
    root = os.path.join(outdir, name)
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(os.path.join(root, "bin"))
    shutil.copyfile(kei, os.path.join(root, "bin", "kei"))
    os.chmod(os.path.join(root, "bin", "kei"), 0o755)
    for f in ["README.md", "README.en.md", "LICENSE-MIT", "LICENSE-APACHE", "CHANGELOG.md"]:
        shutil.copyfile(f, os.path.join(root, f))
    wheels = {}

    z3, wname, url, sha = wheel("z3-solver", Z3, z3_platform)
    wheels["z3-solver"] = (wname, url, sha, Z3)
    solver = [m for m in z3.namelist() if m.endswith("/data/bin/z3")]
    if len(solver) != 1:
        sys.exit("package.py: the z3-solver wheel has no bin/z3")
    extract(z3, solver[0], os.path.join(root, "libexec", "kei", "z3"))
    os.chmod(os.path.join(root, "libexec", "kei", "z3"), 0o755)
    # the wheel carries no license file: take Z3's from the same release
    text = fetch(*Z3_LICENSE)
    os.makedirs(os.path.join(root, "licenses"))
    with open(os.path.join(root, "licenses", "z3.txt"), "wb") as f:
        f.write(text)

    zig, wname, url, sha = wheel("ziglang", ZIG, zig_platform)
    wheels["ziglang"] = (wname, url, sha, ZIG)
    for m in zig.namelist():
        if m.startswith("ziglang/") and not m.endswith("/") and not m.endswith(".py") and "__pycache__" not in m:
            extract(zig, m, os.path.join(root, "libexec", "kei", "zig", m[len("ziglang/"):]))
    os.chmod(os.path.join(root, "libexec", "kei", "zig", "zig"), 0o755)
    shutil.copyfile(os.path.join(root, "libexec", "kei", "zig", "LICENSE"), os.path.join(root, "licenses", "zig.txt"))

    archive = os.path.join(outdir, f"{name}.tar.gz")
    archive_tree(root, name, archive, mtime)
    digest = hashlib.sha256(open(archive, "rb").read()).hexdigest()
    with open(archive + ".sha256", "w") as f:
        f.write(f"{digest}  {name}.tar.gz\n")
    with open(os.path.join(outdir, f"{name}.spdx.json"), "w") as f:
        json.dump(sbom(target, version, name, root, archive, wheels, mtime), f, indent=2, sort_keys=True)
        f.write("\n")
    shutil.rmtree(root)
    print(f"package.py: wrote {archive} ({os.path.getsize(archive) // 1000000} MB) and {name}.spdx.json")


if __name__ == "__main__":
    main()
