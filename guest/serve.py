#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Start trusted QEMU with a private COM2 Rust build channel. Python 3.11+."""
import argparse
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile
import threading
import tomllib

TARGET = "x86_64-unknown-efi64dos"


def read(port, count):
    data = bytearray()
    while len(data) < count:
        block = port.recv(count-len(data))
        if not block:
            raise EOFError
        data.extend(block)
    return bytes(data)


def compile_request(sdk, root, mode, release, manifest, source):
    env = os.environ.copy()
    env["PATH"] = str(sdk / "bin") + os.pathsep + env["PATH"]
    env["CARGO_TARGET_DIR"] = str(root / "target")
    if mode == 0:
        name = "main"
        (root / "main.rs").write_bytes(source)
        exe = root / "main.exe"
        cmd = [sdk/"bin/edos-rustc", "--edition=2024", "main.rs", "-o", exe]
        if release:
            cmd.append("-O")
    else:
        data = tomllib.loads(manifest.decode())
        pkg = data.get("package", {})
        if (not isinstance(pkg, dict) or set(data) - {"package", "dependencies"} or
                data.get("dependencies") or set(pkg) - {"name", "version", "edition", "authors", "description", "license", "publish"}):
            raise ValueError("Only standalone src/main.rs packages without dependencies are supported")
        name = pkg.get("name")
        if not isinstance(name, str) or not re.fullmatch("[a-zA-Z0-9_-]{1,64}", name):
            raise ValueError("Invalid package name")
        (root / "src").mkdir()
        (root / "Cargo.toml").write_bytes(manifest)
        (root / "src/main.rs").write_bytes(source)
        cmd = [sdk/"bin/cargo-efi64dos", "check" if mode == 2 else "build", "--offline"]
        if release:
            cmd.append("--release")
        exe = root/"target"/TARGET/("release" if release else "debug")/(name+".exe")
    result = subprocess.run(cmd, cwd=root, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=45)
    if result.returncode:
        return b"", result.stdout, b""
    image = b"" if mode == 2 else exe.read_bytes()
    if len(image) > 4194304:
        raise ValueError("EDOS executable exceeds 4 MiB")
    return name.encode(), result.stdout, image


def serve(port, sdk):
    with port:
        while True:
            try:
                # OVMF may probe or write to the second UART before boot.
                magic = read(port, 4)
                while magic != b"ERS1":
                    magic = magic[1:] + read(port, 1)
                mode, release, m, s = struct.unpack("<BBII", read(port, 10))
                if mode > 2 or release > 1 or m > 16384 or s > 524288:
                    continue
                manifest, source = read(port, m), read(port, s)
                try:
                    with tempfile.TemporaryDirectory() as tmp:
                        name, diag, image = compile_request(sdk, Path(tmp), mode, release, manifest, source)
                except (ValueError, OSError, subprocess.TimeoutExpired) as e:
                    name, diag, image = b"", (str(e)+"\n").encode(), b""
                diag = diag[:65536]
                print("Rust bridge", mode, name, len(image), flush=True)
                if not name:
                    print(diag.decode(errors="replace"), flush=True)
                port.sendall(struct.pack("<4sIII", b"ERB1", len(name), len(diag), len(image)))
                # Respect the 16550 receive FIFO, including under heavy guest load.
                payload = name + diag + image
                for off in range(0, len(payload), 16):
                    if read(port, 1) != b"+":
                        return
                    port.sendall(payload[off:off+16])
                print("Delivered", len(payload), flush=True)
            except (EOFError, OSError):
                return


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", required=True, type=Path)
    parser.add_argument("--serial-log", default="serial.log")
    parser.add_argument("qemu_args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if not args.qemu_args or args.qemu_args[0] != "--":
        parser.error("Pass QEMU options after --")
    sdk = args.sdk.resolve()
    for tool in ["edos-rustc", "cargo-efi64dos"]:
        if not (sdk/"bin"/tool).is_file():
            parser.error("Install the Rust SDK first")
    host, guest = socket.socketpair()
    with guest:
        vm = subprocess.Popen(["qemu-system-x86_64", "-serial", "file:"+args.serial_log,
            "-chardev", f"socket,id=build,fd={guest.fileno()}", "-serial", "chardev:build",
            *args.qemu_args[1:]], pass_fds=(guest.fileno(),))
    threading.Thread(target=serve, args=(host, sdk), daemon=True).start()
    raise SystemExit(vm.wait())


if __name__ == "__main__":
    main()
