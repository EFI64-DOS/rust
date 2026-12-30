#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Export matching Rust, Cargo and LLVM sources without switching worktrees."""
import argparse
from pathlib import Path
import subprocess as sp
import tempfile

from toolchain import REVISION

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("build", type=Path)
args = parser.parse_args()
upstream = Path(__file__).resolve().parent / "upstream"
destination = args.build.resolve() / REVISION
modules = ("library/backtrace", "src/tools/cargo", "src/llvm-project")
sources = [(upstream, REVISION)]
for module in modules:
    repo = upstream / module
    rev = sp.check_output(["git", "-C", upstream, "rev-parse", REVISION + ":" + module],
                          text=True).strip()
    if not (repo / ".git").exists() or sp.run(
            ["git", "-C", repo, "cat-file", "-e", rev + "^{commit}"]).returncode:
        raise SystemExit(f"Missing {module} at {rev}. Fetch that revision in {repo}.")
    sources.append((repo, rev))

manifest = "".join(f"{rev} {repo.relative_to(upstream)}\n" for repo, rev in sources)
if destination.exists():
    if (destination / ".edos-sources").read_text() != manifest:
        raise SystemExit(f"Unexpected source revisions in {destination}")
else:
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        tree = Path(tmp) / "rust"
        for repo, rev in sources:
            path = tree / repo.relative_to(upstream)
            path.mkdir(parents=True, exist_ok=True)
            print(f"Exporting {repo.name} {rev}", flush=True)
            with sp.Popen(["git", "-C", repo, "archive", rev], stdout=sp.PIPE) as git:
                with git.stdout:
                    sp.run(["tar", "-xf", "-", "-C", path], stdin=git.stdout, check=True)
                if git.wait():
                    raise SystemExit(f"Failed to export {repo}")
        (tree / ".edos-sources").write_text(manifest)
        tree.rename(destination)
print(destination)
