# Rust for EFI64-DOS

This host SDK component cross-compiles Rust 2024 applications for
`x86_64-unknown-efi64dos`. The final executable is an EDOS v1 position-independent
image with separate code and data pages, native musl startup and no Windows
DLL imports. The SDK runs on the host. A separate developer disk runs rustc inside EFI64-DOS.

## Build the SDK

Use a sibling checkout of this directory beside `system`. Keep the upstream
Rust Git repository at `rust/upstream`. The build exports the matching
library sources into its build directory, leaving the checkout unchanged.
The compiler revision must be `995a63205eff9820d50bcdd66137a222c8f67cc2`.
The dated nightly is preferred. A matching installed `nightly` also works.
Set `EDOS_RUST_TOOLCHAIN` to choose another rustup name for the same revision.

From a configured EFI64-DOS workspace with Clang, lld-link, Python 3, Git,
tar and rustup on PATH, run the following. The first build needs the pinned
backtrace-rs commit and locked crates. Set `RUST_BACKTRACE_SOURCE` in CMake
to a local Git checkout to avoid fetching that submodule.

```sh
rustup toolchain install nightly-2026-12-15 --profile minimal
cmake -S system -B cmake-build-debug -DBUILD_RUST=ON
cmake --build cmake-build-debug -j4
cmake --install cmake-build-debug --prefix "$PWD/build/rust-sdk"
export PATH="$PWD/build/rust-sdk/bin:$PATH"
```

If the rest of the SDK is already built, use the `rust-sdk` build target.
The option defaults to off, keeping Rust out of normal OS and ISO builds.

## Native compiler source preparation

With a recursive Rust checkout, use `cmake --build cmake-build-debug --target rust-compiler-sources`.
This exports the SDK revision and its exact Cargo, LLVM and backtrace Git
objects under `cmake-build-debug/rust/compiler-sources/<revision>/`.
It leaves the upstream worktrees at their current commits. The optional
target needs the matching objects available locally, even if a shallow
checkout has a different HEAD. It prepares sources only. Building the SDK
does not build guest rustc or Cargo.

The installed Cargo wrapper sets target-specific cc-rs compiler and
archiver defaults for C dependencies. The `edos-clang` wrapper selects
the EFI64-DOS COFF ABI and SDK headers. Override `EDOS_CLANG` to select
a different Clang executable, or set `CC_x86_64_unknown_efi64dos` and
`AR_x86_64_unknown_efi64dos` to supply a custom toolchain.

## Compile a program

```sh
cargo new hello
cd hello
cargo efi64dos build --release
```

Copy `target/x86_64-unknown-efi64dos/release/hello.exe` to `/bin` or
`/usr/bin` on EFI64-DOS and run `hello`. The default debug build also works.
Use `cargo efi64dos check` for type checking. After replacing the SDK,
clean the target artifacts before relinking an existing project.

The [example](examples/hello/src/main.rs) exercises arguments, collections,
temporary files, directories, file metadata, seeking, clocks and sleeping.
Run `cargo efi64dos build --release --manifest-path rust/examples/hello/Cargo.toml`
from the workspace and copy the resulting `rusthello.exe` to the guest.

## Native standard library

The SDK builds core, alloc, std, panic_abort and the Rust test harness.
Use a matching kernel and SDK. The new entry points are appended to the
existing syscall table.

- Threads use musl pthreads, pthread-key TLS with destructors and kernel
  futexes for parking, mutexes, condition variables, once and read/write
  locks. CPU availability comes from the scheduling affinity mask.
- Commands support inherited streams, files, pipes, null devices and
  captured output. The parent drains both output pipes using poll.
  The executable path comes from the loader via /proc/self/exe.
- EFS supports canonical paths, root link lookup, regular file hard links,
  descriptor permission changes, truncation, advisory locks and modification
  times with one-second precision. The SDK also exposes POSIX record locks.
  Access times and arbitrary symlink creation are unavailable.
- TCP streams, listeners, UDP datagrams and DNS use the kernel IPv4 stack.
  IPv6, multicast membership and linger are unavailable. The kernel reserves
  32 endpoint slots and each endpoint has eight receive or accept slots.
- Panics abort the process. Address-only traces use the linked COFF unwind
  directory for fixed-size frames. A trace stops at unsupported frames.
  Use RUST_BACKTRACE=1 for diagnostics. Panic unwinding and symbol resolution
  are unavailable.
- C calls use the Microsoft x64 ABI with 32-bit C long and 64-bit pointers.
  Static Rust libraries and COFF objects link through lld-link. Native Rust
  dynamic libraries remain unsupported. Set EDOS_RUST_STACK in bytes at link
  time to override the 4 MiB main stack. The range is 64 KiB to 256 MiB.
  The image and libraries share a 2 GiB relative-address window with the
  first 4 MiB reserved. Available contiguous kernel memory and physical RAM
  also constrain the image size.
- Use a CPU with RDRAND or attach a VirtIO entropy device in QEMU with
  `-device virtio-rng-pci`. Without entropy, hash tables fall back to
  address-based keys. Random byte requests fail.

## Guest regression programs

From the workspace with the installed SDK on PATH, run

```sh
edos-rustc --edition=2024 -O rust/examples/native-std.rs -o STDRUN.EXE
edos-rustc --edition=2024 -O --test rust/examples/native-std.rs -o HARNESS.EXE
```

Copy both files to /bin on a disposable EFS disk with at least 140 MiB
free. Run `stdrun` and `harness` in the guest. The large test uses a 130 MiB
static array, spawns a second copy and requires /bin/cat.exe. Use 1536 MiB
of guest RAM and four CPUs for this test. The harness tests thread cleanup,
file mapping, locks, backtraces and path discovery. The SDK also supports
`cargo efi64dos test --no-run` to cross-compile tests for transfer to the
guest. Test cases run in subprocesses because the target aborts on panic.

Original port sources use MIT. The Rust library and backtrace-rs retain their
upstream licenses. The SDK installs Rust copyright and license files under
`share/doc/efi64dos/rust`.

## Standalone guest compiler

Build the SDK above, including its current linker wrapper, and the sibling
LLVM guest and host targets described in `llvm/README.md`. The bootstrap
uses the pinned Rust sources, the matching SDK compiler and the guest LLVM
archives. Run these commands from the workspace. Use a fresh staging
directory so older standard-library files cannot shadow the current ones.

```sh
python3 rust/guest/native/build.py --sdk "$PWD/build/rust-sdk" --stage build/native/stage
cmake -S system -B cmake-build-debug -DDEVELOPER_TOOLS_ROOT="$PWD/build/native/stage"
cmake --build cmake-build-debug --target tools-bootdisk -j4
qemu-system-x86_64 -cpu max -smp 4 -m 3072 -device virtio-rng-pci \
  -netdev user,id=n0 -device e1000,netdev=n0,romfile= \
  -drive file=cmake-build-debug/efi64dos-tools.img,format=raw,if=ide,snapshot=on
```

Pass `--offline` to the bootstrap if the host Cargo cache already contains
the locked compiler and Cargo dependencies. The developer disk contains
upstream rustc, Cargo and the COFF LLD linker with EDOS packing in
`/usr/bin`, plus rlibs and metadata in `/usr/lib/rustlib`. It is separate
from the installer. No host compiler service is needed. Snapshot mode
discards the project and crate cache when QEMU exits.

In a writable guest directory, try the example from
`guest/native/registry-smoke.sh` after DHCP completes.

```sh
cargo new sample
cd sample
echo 'itoa = "1"' >> Cargo.toml
echo 'fn main() { println!("crate result = {}", itoa::Buffer::new().format(42)); }' > src/main.rs
cargo run
cargo clean
cargo run --locked --offline
```

Cargo reads the sparse crates.io index through the OS HTTPS service,
resolves versions, checks crate checksums and caches downloads under
`$CARGO_HOME` (default `$HOME/.cargo`). Keep the project and cache on
writable EFS. The default temporary filesystem is small. Both runs should
print `crate result = 42`. Cleaning removes the target directory while
leaving downloaded sources and `Cargo.lock` intact. Use `cargo fetch` while online to populate the
cache ahead of an offline build.

For a crate with a build script and a transitive build dependency, try
the following in a separate writable directory. The expected output is
`abs = 17`. Cargo compiles `autocfg` first, then uses it to build `num-traits`.

```sh
cargo new math
cd math
echo 'num-traits = "0.2"' >> Cargo.toml
echo 'fn main() { println!("abs = {}", num_traits::abs(-17)); }' > src/main.rs
cargo run
```

### Git dependencies

The bootstrap also builds the sibling `git` port. Keep its pinned checkout
under `git/upstream`. See `git/README.md` for dependencies and network limits.
Cargo invokes `/usr/bin/git.exe` directly. New projects use Git unless you
select `cargo new --vcs none` or Cargo detects an existing repository.

Use `cargo add itoa --git https://github.com/dtolnay/itoa` for the
default branch. Include the package name when the repository contains
multiple packages. To pin a tag, add this under `[dependencies]` in
`Cargo.toml` instead.

```toml
itoa = { git = "https://github.com/dtolnay/itoa", tag = "1.0.19" }
```

Run `cargo run` online once. Cargo records the resolved commit in
`Cargo.lock` and keeps a bare database and revision checkouts in
`$CARGO_HOME/git`. Run `cargo clean` then `cargo run --locked --offline`
to rebuild from the local cache. See `guest/native/git-smoke.sh` for a
complete example. The backend accepts public HTTPS repositories using
Git protocol v2 and a default branch, named branch, tag or full commit ID.
Submodules, SSH, private repositories and pushes are unavailable.

### Limits

The crates.io transport uses public HTTPS GET requests. The OS limits
each HTTPS response to 8 MiB. Authenticated registries, publishing and
HTTP proxies are unavailable. EFS limits individual names
to 55 bytes. Crates requiring other platform APIs, native dependencies
or dynamically loaded procedural macros may fail. The compiler uses
single-threaded LLVM code generation and abort-on-panic.

## Optional legacy QEMU build service

The following alternative builds the older COM2 clients in a separate
staging directory. They forward compilation and checking to the host.
Keep that directory separate from the standalone tools.

Use only trusted guests and source. The host compiler runs with your
user account's filesystem permissions. Rust macros can read host files
and environment variables at compile time. The service uses a private
socket pair with QEMU and opens no network listener. Do not expose COM2
to other devices. The service accepts one source file, up to 512 KiB,
and an optional Cargo manifest up to 16 KiB. It returns diagnostics and
EDOS binaries up to 4 MiB. Cargo runs offline in a new temporary project.
Dependencies, build scripts, workspaces and multi-file modules are unsupported.

After installing the updated SDK, build the guest commands from the workspace.

```sh
sdk="$PWD/build/rust-sdk"
dest="$PWD/build/tools-stage"
cmake -S rust/guest -B build/rust/clients \
    -DCMAKE_TOOLCHAIN_FILE="$sdk/lib/cmake/efi64dos/efi64dos-toolchain.cmake"
cmake --build build/rust/clients -j4
cmake --install build/rust/clients --prefix "$dest"
```

Stage the NASM guest build in the same directory using the instructions
in `nasm/README.md`. Build the separate developer disk and start it with
Python 3.11 or newer. Use a writable disk copy to retain work across boots.

```sh
cmake -S system -B cmake-build-debug -DDEVELOPER_TOOLS_ROOT="$dest"
cmake --build cmake-build-debug --target tools-bootdisk -j4
python3.14 rust/guest/serve.py --sdk "$sdk" -- \
    -m 1024 -drive file=cmake-build-debug/efi64dos-tools.img,format=raw,if=ide,snapshot=on
```

In the guest, load the driver as root and try a project.

```sh
insmod /usr/lib/rustlink.kd
cd /tmp
cargo new hello
cd hello
cargo check
cargo build
cargo run --release
rustc src/main.rs -O -o example.exe
./example.exe
```

Use `cargo run -- arg1 arg2` for arguments. The guest can unload the
driver with `rmmod rustlink` when no build is in progress.
For single files on the host, use `edos-rustc --edition=2024 main.rs -o main.exe`.
