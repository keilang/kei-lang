#!/usr/bin/env python3
"""Write the Homebrew formula for a release (roadmap D5, ADR 0051).

    python3 tools/homebrew.py VERSION DIST > kei.rb

DIST holds the release archives and their .sha256 files (tools/package.py).
The formula installs the whole archive, so kei keeps finding the Z3 and Zig
it was released with.
"""

import os
import sys

REPO = "kunihiko-t/kei-lang"
TARGETS = [
    ("on_macos", "on_arm", "aarch64-apple-darwin"),
    ("on_macos", "on_intel", "x86_64-apple-darwin"),
    ("on_linux", "on_arm", "aarch64-unknown-linux-musl"),
    ("on_linux", "on_intel", "x86_64-unknown-linux-musl"),
]


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: homebrew.py VERSION DIST")
    version, dist = sys.argv[1:]
    blocks = {}
    for os_block, cpu_block, target in TARGETS:
        name = f"kei-{version}-{target}.tar.gz"
        digest = open(os.path.join(dist, name + ".sha256")).read().split()[0]
        url = f"https://github.com/{REPO}/releases/download/{version}/{name}"
        blocks.setdefault(os_block, []).append(f'    {cpu_block} do\n      url "{url}"\n      sha256 "{digest}"\n    end\n')
    body = "".join(f"  {b} do\n{''.join(cs)}  end\n\n" for b, cs in blocks.items())
    print(f'''class Kei < Formula
  desc "Programming language whose compiler proves programs correct"
  homepage "https://github.com/{REPO}"
  version "{version.lstrip("v")}"
  license any_of: ["MIT", "Apache-2.0"]

{body}  def install
    libexec.install Dir["*"]
    bin.install_symlink libexec/"bin/kei"
  end

  test do
    (testpath/"hello.kei").write "fn main(io: Io) {{\\n    println(io, \\"hello\\")\\n}}\\n"
    assert_equal "hello\\n", shell_output("#{{bin}}/kei run hello.kei")
  end
end''')


if __name__ == "__main__":
    main()
