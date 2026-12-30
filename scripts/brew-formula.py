#!/usr/bin/env python3
"""Print the Homebrew formula for one release.

Usage: brew-formula.py VERSION SHA256SUMS > zein.rb

VERSION is the number without the "v", for example 0.1.0. SHA256SUMS is the checksum file of the release.
The formula has a block for each platform that has an archive in the file.
"""
import re
import sys

version, sums_path = sys.argv[1], sys.argv[2]
if not re.fullmatch(r"\d+\.\d+\.\d+", version):
    sys.exit(f"bad version: {version}")

sums = {}
for line in open(sums_path):
    digest, name = line.split()
    sums[name.lstrip("*")] = digest


def block(target, indent):
    name = f"zein-v{version}-{target}.tar.gz"
    if name not in sums:
        return None
    if not re.fullmatch(r"[0-9a-f]{64}", sums[name]):
        sys.exit(f"bad checksum for {name}")
    pad = " " * indent
    url = f"https://github.com/PabloAlcoleaSesse/zein/releases/download/v#{{version}}/zein-v#{{version}}-{target}.tar.gz"
    return f'{pad}url "{url}"\n{pad}sha256 "{sums[name]}"\n'


mac = []
for kind, target in (("on_arm", "aarch64-apple-darwin"), ("on_intel", "x86_64-apple-darwin")):
    b = block(target, 6)
    if b:
        mac.append(f"    {kind} do\n{b}    end\n")
linux = []
for kind, target in (("on_arm", "aarch64-unknown-linux-gnu"), ("on_intel", "x86_64-unknown-linux-gnu")):
    b = block(target, 6)
    if b:
        linux.append(f"    {kind} do\n{b}    end\n")
if not mac or not linux:
    sys.exit("the checksum file has no macOS or no Linux archive")

out = f'''class Zein < Formula
  desc "Fast, modeless terminal text editor"
  homepage "https://github.com/PabloAlcoleaSesse/zein"
  version "{version}"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
{"".join(mac)}  end

  on_linux do
'''
if len(linux) == 1:
    arch = "arm64" if "on_arm" in linux[0] else "x86_64"
    out += f"    depends_on arch: :{arch}\n\n"
out += f'''{"".join(linux)}  end

  def install
    bin.install "zein"
    doc.install "README.md"
    doc.install Dir["docs/*"]
  end

  test do
    assert_predicate bin/"zein", :executable?
  end
end
'''
sys.stdout.write(out)
