#!/usr/bin/env python3
"""Make a release archive of kei with its solver and C compiler (roadmap D5,
ADR 0051).

    python3 tools/package.py TARGET VERSION KEI_BINARY OUTDIR

writes OUTDIR/kei-VERSION-TARGET.tar.gz and its .sha256. The archive holds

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
"""

import hashlib
import io
import json
import os
import shutil
import sys
import tarfile
import time
import urllib.request
import zipfile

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


def wheel(project, version, platform):
    """The bytes of the project's wheel for the platform, checked."""
    files = json.loads(download(f"https://pypi.org/pypi/{project}/{version}/json"))["urls"]
    for f in files:
        name = f["filename"]
        if name.endswith(".whl") and f"-py3-none-{platform}" in name:
            data = download(f["url"])
            got = hashlib.sha256(data).hexdigest()
            if got != f["digests"]["sha256"]:
                sys.exit(f"package.py: {name}: SHA-256 {got} is not the published {f['digests']['sha256']}")
            print(f"package.py: {name} ({len(data) // 1000000} MB, SHA-256 checked)")
            return zipfile.ZipFile(io.BytesIO(data))
    sys.exit(f"package.py: no {project} {version} wheel for {platform}")


def extract(zf, member, dest):
    """One file of a wheel, keeping its executable bit."""
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with zf.open(member) as src, open(dest, "wb") as out:
        shutil.copyfileobj(src, out)
    mode = (zf.getinfo(member).external_attr >> 16) & 0o777
    os.chmod(dest, mode or 0o644)


def main():
    if len(sys.argv) != 5 or sys.argv[1] not in PLATFORMS:
        sys.exit(f"usage: package.py TARGET VERSION KEI_BINARY OUTDIR (TARGET: {', '.join(PLATFORMS)})")
    target, version, kei, outdir = sys.argv[1:]
    z3_platform, zig_platform = PLATFORMS[target]
    name = f"kei-{version}-{target}"
    root = os.path.join(outdir, name)
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(os.path.join(root, "bin"))
    shutil.copy2(kei, os.path.join(root, "bin", "kei"))
    os.chmod(os.path.join(root, "bin", "kei"), 0o755)
    for f in ["README.md", "README.en.md", "LICENSE-MIT", "LICENSE-APACHE", "CHANGELOG.md"]:
        shutil.copy2(f, root)

    z3 = wheel("z3-solver", Z3, z3_platform)
    solver = [m for m in z3.namelist() if m.endswith("/data/bin/z3")]
    if len(solver) != 1:
        sys.exit("package.py: the z3-solver wheel has no bin/z3")
    extract(z3, solver[0], os.path.join(root, "libexec", "kei", "z3"))
    os.chmod(os.path.join(root, "libexec", "kei", "z3"), 0o755)
    # the wheel carries no license file: take Z3's from the same release
    text = download(Z3_LICENSE[0])
    if hashlib.sha256(text).hexdigest() != Z3_LICENSE[1]:
        sys.exit("package.py: Z3's LICENSE.txt is not the pinned one")
    os.makedirs(os.path.join(root, "licenses"))
    with open(os.path.join(root, "licenses", "z3.txt"), "wb") as f:
        f.write(text)

    zig = wheel("ziglang", ZIG, zig_platform)
    for m in zig.namelist():
        if m.startswith("ziglang/") and not m.endswith("/") and not m.endswith(".py") and "__pycache__" not in m:
            extract(zig, m, os.path.join(root, "libexec", "kei", "zig", m[len("ziglang/"):]))
    os.chmod(os.path.join(root, "libexec", "kei", "zig", "zig"), 0o755)
    shutil.copy2(os.path.join(root, "libexec", "kei", "zig", "LICENSE"), os.path.join(root, "licenses", "zig.txt"))

    archive = os.path.join(outdir, f"{name}.tar.gz")
    with tarfile.open(archive, "w:gz") as t:
        t.add(root, arcname=name)
    digest = hashlib.sha256(open(archive, "rb").read()).hexdigest()
    with open(archive + ".sha256", "w") as f:
        f.write(f"{digest}  {name}.tar.gz\n")
    shutil.rmtree(root)
    print(f"package.py: wrote {archive} ({os.path.getsize(archive) // 1000000} MB)")


if __name__ == "__main__":
    main()
