# SPDX-License-Identifier: MIT
"""Match the compiler to the standard library. Never update rustup implicitly."""
import os
import subprocess
import sys

REVISION = "995a63205eff9820d50bcdd66137a222c8f67cc2"
NIGHTLY = "nightly-2026-12-15"
TARGET = "x86_64-unknown-efi64dos"


def compiler():
    selected = os.environ.get("EDOS_RUST_TOOLCHAIN")
    for name in ([selected] if selected else [NIGHTLY, "nightly"]):
        result = subprocess.run(["rustup", "run", name, "rustc", "-Vv"],
                                capture_output=True, text=True)
        if not result.returncode and "commit-hash: " + REVISION in result.stdout:
            return name
    sys.exit(f"Rust compiler mismatch. Install with rustup toolchain install {NIGHTLY} --profile minimal")
