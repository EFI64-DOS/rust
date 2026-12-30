# SPDX-License-Identifier: MIT
"""Apply port edits only to prepare_compiler.py's private source export."""
from pathlib import Path
import os
import shutil
import sys

root = Path(sys.argv[1]).resolve()
if not (root / '.edos-sources').exists() or (root / '.git').exists():
    sys.exit('Expected the private compiler source export')


def edit(name, a, b):
    path = root / name
    text = path.read_text()
    if b in text:
        return
    if a not in text:
        raise RuntimeError(f"Unexpected source version in {name}: {a}")
    path.write_text(text.replace(a, b))


def registry_source(package):
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    source = next((home / "registry/src").glob("*/" + package), None)
    if not source:
        sys.exit(f"Missing {package}. Bootstrap once without --offline.")
    return source


edit('compiler/rustc_driver/Cargo.toml','crate-type = ["dylib"]','crate-type = ["rlib"]')
edit('compiler/rustc_data_structures/Cargo.toml','not(target_arch = "wasm32")','not(any(target_os = "efi64dos",target_arch = "wasm32"))')
edit('compiler/rustc_data_structures/src/memmap.rs','any(miri, target_arch = "wasm32")','any(miri, target_arch = "wasm32", target_os = "efi64dos")')
for f in ['Cargo.toml','src/lib.rs']:
    edit('compiler/rustc_driver_impl/'+f,'not(target_family = "wasm")','not(any(target_family = "wasm",target_os = "efi64dos"))')
edit('compiler/rustc_session/src/filesearch.rs','fn current_dll_path()', '''#[cfg(target_os="efi64dos")]
pub unsafe fn dll_path(_: *mut std::ffi::c_void) -> Result<PathBuf,String> {
    std::env::current_exe().map_err(|e|e.to_string())
}
fn current_dll_path()''')
lib=root/'edos-libloading'
if not lib.exists():
    shutil.copytree(registry_source('libloading-0.9.0'),lib)
    for p in (lib/'src').rglob('*.rs'):
        s=p.read_text().replace('std::os::unix::ffi::OsStrExt::as_bytes(self)','self.as_encoded_bytes()')
        s=s.replace('target_os = "linux"', 'any(target_os = "linux",target_os = "efi64dos")')
        p.write_text(''.join(l.replace('unix','any(unix,target_os="efi64dos")') if l.strip().startswith('#[cfg(') else l for l in s.splitlines(True)))
edit('compiler/rustc_llvm/build.rs','fn main() {', '''fn main() {
    if std::env::var("TARGET").unwrap().ends_with("efi64dos") {
        println!("cargo:rustc-cfg=llvm_component=\\"x86\\"");
        return;
    }''')
clib=root/'edos-libc'
if not clib.exists():
    shutil.copytree(registry_source('libc-0.2.191'),clib)
edit('edos-libc/src/lib.rs','// non-supported targets: empty...', '''#[cfg(target_os="efi64dos")]
        pub use core::ffi::{c_char,c_int,c_uint,c_uchar,c_ulonglong};
        #[cfg(target_os="efi64dos")]
        pub type size_t=usize;
        #[cfg(target_os="efi64dos")]
        extern "C" { pub fn free(p:*mut c_void); }''')
edit('Cargo.toml','#[patch.crates-io]', '[patch.crates-io]\nlibc = { path = "edos-libc" }\nlibloading = { path = "edos-libloading" }')
edit('compiler/rustc/src/main.rs','fn main() -> ExitCode {','''fn main() -> ExitCode {
    unsafe extern "C" { fn __main(); }
    unsafe { __main(); }''')
edit('compiler/rustc/build.rs','fn main() {','''fn main() {
    println!("cargo:rerun-if-env-changed=EDOS_LINK_INPUTS");
    for path in env::split_paths(&env::var_os("EDOS_LINK_INPUTS").unwrap_or_default()) {
        println!("cargo:rustc-link-arg={}",path.display());
    }''')
edit('edos-libloading/Cargo.toml','[target."cfg(unix)".dependencies.cfg-if]', '[dependencies.cfg-if]')
edit('edos-libloading/src/as_filename.rs','std::os::unix::ffi::OsStringExt::into_vec(self)','self.into_encoded_bytes()')
edit('compiler/rustc_fs_util/src/lib.rs','#[cfg(windows)]\npub fn path_to_c_string', '#[cfg(any(windows,target_os="efi64dos"))]\npub fn path_to_c_string')
spec=root/'compiler/rustc_target/src/spec'
if not (spec/"edos.json").exists(): shutil.copyfile(Path(__file__).resolve().parents[2]/'x86_64-unknown-efi64dos.json',spec/'edos.json')
edit('compiler/rustc_target/src/spec/mod.rs','fn load_builtin(target: &str) -> Option<Target> {','''fn load_builtin(target: &str) -> Option<Target> {
            if target == "x86_64-unknown-efi64dos" {
                return Some(Target::from_json(include_str!("edos.json")).unwrap().0);
            }''')
for ffi in ('ffi','enzyme_ffi'):
    edit('compiler/rustc_codegen_llvm/src/llvm/'+ffi+'.rs','#[link(name = "llvm-wrapper", kind = "static")]','// LLVM wrappers are linked by rustc-main on EFI64-DOS.')
edit('compiler/rustc_session/src/options.rs','codegen_units: Option<usize> = (None,','codegen_units: Option<usize> = (Some(1),')
edit('compiler/rustc_codegen_llvm/src/llvm_util.rs','if !llvm::LLVMIsMultithreaded().is_true() {','if (sess.opts.jobs.backend.is_parallel() || sess.opts.jobs.frontend.is_parallel()) && !llvm::LLVMIsMultithreaded().is_true() {')
edit('compiler/rustc_session/src/config.rs','Jobs { frontend, backend, linker }','''if cfg!(target_os = "efi64dos") {
        Jobs { frontend: JobsMode::Sequential, backend: JobsMode::Sequential, linker: LinkerJobs::Default }
    } else { Jobs { frontend, backend, linker } }''')
# The cross-built standard library records the JSON target's content hash.
# Supply that same specification by default for native invocations.
edit('compiler/rustc_driver_impl/src/args.rs','''        guar.raise_fatal();
    }
    args
}''','''        guar.raise_fatal();
    }
    if args.len() > 1 && !args.iter().any(|a| a == "--target" || a.starts_with("--target=")) {
        args.push("-Zunstable-options".into());
        args.push("--target=/usr/lib/rustlib/x86_64-unknown-efi64dos/x86_64-unknown-efi64dos.json".into());
        args.push("-Clinker=/usr/bin/efi64dos-rust-link.exe".into());
        args.push("-Cforce-unwind-tables=yes".into());
    }
    args
}''')
# Let rustc's own stable hash shortening preserve unique CGU object names.
edit('compiler/rustc_session/src/config.rs','pub const MAX_FILENAME_LENGTH: usize = 143; // ecryptfs limits filenames to 143 bytes see #49914','pub const MAX_FILENAME_LENGTH: usize = 48; // EFS allows 55 bytes, leave room for temporary suffixes')

# rustc uses rand while creating incremental compilation sessions.
rng = root / 'edos-getrandom'
if not rng.exists():
    shutil.copytree(registry_source('getrandom-0.3.3'), rng)
edit('Cargo.toml', 'libloading = { path = "edos-libloading" }',
     'libloading = { path = "edos-libloading" }\ngetrandom = { path = "edos-getrandom" }')
edit('edos-getrandom/src/backends.rs', 'if #[cfg(getrandom_backend = "custom")]',
     '''if #[cfg(target_os="efi64dos")] {
        mod edos;
        pub use edos::*;
    } else if #[cfg(getrandom_backend = "custom")]''')
edit('edos-getrandom/src/error.rs', 'getrandom_backend = "rdrand"',
     'all(getrandom_backend = "rdrand",not(target_os="efi64dos"))')
backend = Path(__file__).parent / 'upstream-cargo/random.rs'
target = rng / 'src/backends/edos.rs'
if not target.exists() or target.read_bytes() != backend.read_bytes():
    shutil.copyfile(backend, target)
