#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the SDK's static Rust sysroot from pinned sources."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
from toolchain import compiler, REVISION, TARGET

src = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("build", type=Path)
parser.add_argument("--backtrace", type=Path, default=src / "upstream/library/backtrace")
args = parser.parse_args()
build = args.build.resolve()
build.mkdir(parents=True, exist_ok=True)
rust = compiler()
upstream = src / "upstream"
target = src / (TARGET + ".json")


def archive(repo, revision, dest, *paths):
    with tempfile.TemporaryFile() as tar:
        sp.run(["git", "-C", repo, "archive", revision, *paths], stdout=tar, check=True)
        tar.seek(0)
        sp.run(["tar", "xf", "-", "-C", dest], stdin=tar, check=True)


if not (upstream / ".git").exists():
    sys.exit("Clone https://github.com/rust-lang/rust.git into rust/upstream first")
archive(upstream, REVISION, build, "library", "LICENSE-MIT", "LICENSE-APACHE", "COPYRIGHT")
library = build / "library"
bt = sp.check_output(["git", "-C", upstream, "rev-parse", REVISION + ":library/backtrace"], text=True).strip()
repo = args.backtrace.resolve()
if not (repo / ".git").exists():
    repo = build / "backtrace-src"
    if not (repo / ".git").exists():
        sp.run(["git", "init", "-q", repo], check=True)
if sp.run(["git", "-C", repo, "cat-file", "-e", bt], stderr=sp.DEVNULL).returncode:
    if os.getenv("EDOS_OFFLINE") == "ON" or repo != build / "backtrace-src":
        sys.exit(f"Missing backtrace-rs commit {bt} in {repo}")
    sp.run(["git", "-C", repo, "fetch", "--depth=1",
            "https://github.com/rust-lang/backtrace-rs.git", bt], check=True)
archive(repo, bt, library / "backtrace")
sp.run([sys.executable, src / "overlay.py", library], check=True)

env = dict(os.environ, CARGO_TARGET_DIR=str(build / "cargo"),
           RUSTFLAGS="-Zforce-unstable-if-unmarked -Cpanic=abort -Cforce-unwind-tables=yes")
if os.getenv("EDOS_OFFLINE") == "ON":
    env["CARGO_NET_OFFLINE"] = "true"
env.pop("CARGO_ENCODED_RUSTFLAGS", None)
cmd = ["rustup", "run", rust, "cargo", "build", "-Zjson-target-spec",
       "--target", target, "--locked", "--release", "--message-format=json-render-diagnostics",
       "-p", "std", "-p", "panic_abort", "-p", "test", "--features", "std/backtrace-trace-only"]
artifacts = []
with sp.Popen(cmd, cwd=library, stdout=sp.PIPE, env=env, text=True) as proc:
    for line in proc.stdout:
        message = json.loads(line)
        for file in message.get("filenames", []):
            if file.endswith((".rlib", ".rmeta")):
                artifacts.append(Path(file))
    if proc.wait():
        sys.exit(proc.returncode)
if not any(f.name.startswith("libstd-") and f.suffix==".rlib" for f in artifacts):
    sys.exit("Missing std archive")
out = build / "lib"
out.mkdir(exist_ok=True)
for previous in out.glob("lib*.r*"):
    if previous.name not in {f.name for f in artifacts}:
        previous.unlink()
for artifact in artifacts:
    shutil.copy2(artifact, out)
