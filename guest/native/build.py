#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Bootstrap the native EDOS compiler and upstream Cargo."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from concurrent.futures import ThreadPoolExecutor

here = Path(__file__).resolve().parent
rust = here.parents[1]
llvm = rust.parent / "llvm"
sys.path.insert(0, str(rust))
from toolchain import REVISION, TARGET

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--sdk", type=Path)
parser.add_argument("--linker-only", action="store_true", help="Build just guest lld-link.exe")
parser.add_argument("--llvm", type=Path, default=Path("build/llvm"))
parser.add_argument("--work", type=Path, default=Path("build/native"))
parser.add_argument("--sources", type=Path, default=Path("cmake-build-debug/rust/compiler-sources"))
parser.add_argument("--stage", type=Path, required=True)
parser.add_argument("-j", type=int, default=4)
parser.add_argument("--offline", action="store_true")
args = parser.parse_args()
if not args.linker_only and not args.sdk: parser.error("--sdk is required for Rust")
work, ll, stage = (p.resolve() for p in (args.work, args.llvm, args.stage))
src = args.sources.resolve() / REVISION
lld = llvm / "upstream/lld"
obj = work / "lld"
rt = ll / "runtime"
bins = stage / "usr/bin"
for directory in (obj / "lld/Common", bins):
    directory.mkdir(parents=True, exist_ok=True)

def run(*cmd, cwd=None):
    sp.run(cmd, check=True, cwd=cwd)

def write(path, text):
    if not path.exists() or path.read_text() != text:
        path.write_text(text)

for key in ("CPATH", "C_INCLUDE_PATH", "CPLUS_INCLUDE_PATH"):
    os.environ.pop(key, None)
if not args.linker_only:
    sdk = args.sdk.resolve()
    os.environ.update(PATH=str(sdk / "bin") + os.pathsep + os.environ["PATH"],
                      RUSTC_BOOTSTRAP="1", CARGO_TARGET_DIR=str(work / "compiler-target"))
    run(sys.executable, rust / "prepare_compiler.py", args.sources)
    if not args.offline:
        for directory in (src, src / "src/tools/cargo"):
            run("cargo", "efi64dos", "fetch", cwd=directory)
    run(sys.executable, here / "port.py", src)
run("cmake", "--build", rt, "-j", str(args.j))
run("cmake", "--build", ll / "guest", "-j", str(args.j), "--target",
    "LLVMCoverage", "LLVMLTO", "LLVMDTLTO", "LLVMWindowsDriver", "LLVMWindowsManifest")
run(ll / "host/bin/llvm-tblgen", "-gen-opt-parser-defs", "-I", llvm / "upstream/llvm/include",
    lld / "COFF/Options.td", "-o", obj / "Options.inc", "--write-if-changed")
write(obj / "lld/Common/Version.inc", '#define LLD_VERSION_STRING "24.0.0git"\n')
write(obj / "VCSVersion.inc", "")
driver = [sys.executable, llvm / "driver.py", "--work", ll, "--with-llvm", "-Os"]
includes = ["-I" + str(lld / "include"), "-I" + str(obj)]
wrappers = [] if args.linker_only else sorted((src / "compiler/rustc_llvm/llvm-wrapper").glob("*.cpp"))
sources = sorted((lld / "Common").glob("*.cpp")) + sorted((lld / "COFF").glob("*.cpp"))
# The no-exceptions libc++ runtime cannot construct std::future. Keep
# upstream's deferred reads and invoke the closures on the linker thread.
original = lld / "COFF/Driver.cpp"
text = original.read_text()
start = text.index("#if _WIN64", text.index("static std::future<MBErrPair>"))
end = text.index("    auto mbOrErr = MemoryBuffer::getFile", start)
text = text[:start] + "  return [=]() {\n" + text[end:]
text = text.replace("  });\n}\n\nllvm::Triple::ArchType LinkerDriver::getArch",
                    "  };\n}\n\nllvm::Triple::ArchType LinkerDriver::getArch")
text = text.replace("std::future<MBErrPair>", "std::function<MBErrPair()>")
text = text.replace("future->get()", "(*future)()")
write(obj / "Driver.cpp", text)
sources[sources.index(original)] = obj / "Driver.cpp"
includes.extend(["-I" + str(lld / "COFF")])
sources.append(llvm / "upstream/libcxx/src/regex.cpp")

def compile_object(source):
    out = (work if source in wrappers else obj) / (source.name + ".obj")
    flags = ["-std=c++23", "-D_LIBCPP_BUILDING_LIBRARY"] if source.name == "regex.cpp" else ["-std=c++20"]
    deps = [source, rt / "CMakeCache.txt"]
    if source in sources:
        deps.append(obj / "Options.inc")
    if not out.exists() or any(d.stat().st_mtime > out.stat().st_mtime for d in deps):
        run(*driver, *flags, *includes, "-c", source, "-o", out)
    return out

with ThreadPoolExecutor(args.j) as pool:
    objects = list(pool.map(compile_object, sources))
    shim = list(pool.map(compile_object, wrappers))
run(*driver, "-std=c++20", *includes, llvm / "src/lld-link.cpp", *objects,
    "-o", bins / "lld-link.exe")
if args.linker_only: sys.exit(0)
run(*driver, "-std=c++20", *includes, here / "link.cpp", *objects,
    "-o", bins / "efi64dos-rust-link.exe")

identity = sp.check_output([sdk / "bin/edos-rustc", "-vV"], text=True).splitlines()
version = next(line.split()[1] for line in identity if line.startswith("release:"))
if f"commit-hash: {REVISION}" not in identity:
    sys.exit("Installed SDK does not match compiler sources")
inputs = [rt / "CMakeFiles/start.dir/init.c.o", *shim,
          *sorted((ll / "guest/lib").glob("libLLVM*.a")), *sorted(rt.glob("*.a"))]
os.environ.update(EDOS_BUILTINS=str(rt / "libedosbuiltins.a"),
                  EDOS_LINK_INPUTS=os.pathsep.join(map(str, inputs)),
                  EDOS_RUST_STACK="16777216", RUSTC_INSTALL_BINDIR="bin",
                  CFG_RELEASE=version, CFG_RELEASE_CHANNEL="nightly", CFG_VERSION=identity[0].removeprefix("rustc "),
                  CFG_VER_HASH=REVISION,
                  CFG_COMPILER_HOST_TRIPLE=TARGET, CFG_DEFAULT_CODEGEN_BACKEND="llvm",
                  CFG_LIBDIR_RELATIVE="lib", CARGO_PROFILE_DEV_DEBUG="0",
                  CARGO_PROFILE_DEV_OPT_LEVEL="1", CARGO_PROFILE_DEV_INCREMENTAL="false",
                  CARGO_PROFILE_DEV_CODEGEN_UNITS="32")
build = ["cargo", "efi64dos", "build", "-j", str(args.j)]
if args.offline:
    build.append("--offline")
run(*build, "-p", "rustc-main", "--features", "llvm", cwd=src)
target = work / "compiler-target" / TARGET
shutil.copy2(target / "debug/rustc-main.exe", bins / "rustc.exe")
# Build Cargo in its own workspace. Use the locked upstream sources and
# the same guest ABI, arithmetic helpers and SDK as the compiler.
cargo_port = here / "upstream-cargo"
cargo_tree = work / "upstream/cargo"
run(sys.executable, cargo_port / "prepare.py", src / "src/tools/cargo", cargo_tree)
sqlite = work / "sqlite.obj"
run(sdk / "bin/edos-clang", "-Os", "-c", cargo_port / "sqlite.c", "-o", sqlite)
os.environ.update(EDOS_SQLITE=str(sqlite), CARGO_TARGET_DIR=str(work / "cargo-target"))
run(*build, "--bin", "cargo", cwd=cargo_tree)
shutil.copy2(work / "cargo-target" / TARGET / "debug/cargo.exe", bins / "cargo.exe")
lib = sdk / "lib/rustlib" / TARGET
dest = stage / "usr/lib/rustlib" / TARGET
(dest / "lib").mkdir(parents=True, exist_ok=True)
for file in (lib / (TARGET + ".json"), *lib.glob("*.obj"), sdk / "lib/libefi64dos_musl.a", rt / "libedosbuiltins.a"):
    shutil.copy2(file, dest)
for file in (lib / "lib").glob("*.r*"):
    shutil.copy2(file, dest / "lib")
docs = sdk / "share/doc/efi64dos/rust"
(stage / "usr/share").mkdir(exist_ok=True)
notices = [docs / "COPYRIGHT", docs / "LICENSE-MIT", docs / "LICENSE-APACHE",
           cargo_tree / "LICENSE-MIT", cargo_tree / "LICENSE-APACHE",
           cargo_tree / "LICENSE-THIRD-PARTY",
           llvm / "upstream/llvm/LICENSE.TXT", lld / "LICENSE.TXT"]
(stage / "usr/share/RUST-LICENSE.txt").write_bytes(b"\n".join(f.read_bytes() for f in notices))

# The guest Cargo backend uses the native CLI for Git dependency resolution.
run(sys.executable, rust.parent / "git/build.py", "--sdk", sdk, "--stage", stage,
    "--work", work / "git", "-j", str(args.j))
