# SPDX-License-Identifier: MIT
"""Install the EFI64-DOS platform into a private copy of Rust's library tree."""
from pathlib import Path
import sys

root = Path(sys.argv[1]) / 'std/src/sys'
src = Path(__file__).parent / 'src'

def edit(path,old,new):
    p=root/path
    text=p.read_text()
    if old not in text:
        raise ValueError(f'Rust source version mismatch in {path}: {old}')
    p.write_text(text.replace(old,new))

def select(name,export):
    path=name+'/mod.rs'
    p=root/path
    p.write_text(p.read_text().replace('cfg_select! {','''cfg_select! {
    target_os = "efi64dos" => {
        mod efi64dos;
        '''+export+'''
    }''',1))

edit('../../build.rs','|| target_os == "vexos"', '|| target_os == "efi64dos"\n        || target_os == "vexos"')
# Reuse std's pthread-key TLS, destructor guard and futex synchronization.
edit('thread_local/mod.rs','            target_os = "teeos",','            target_os = "teeos", target_os = "efi64dos",')
edit('thread_local/key/unix.rs','#[cfg(all(target_os = "wasi", target_env = "p1", target_feature = "atomics"))]',
     '#[cfg(any(target_os = "efi64dos", all(target_os = "wasi", target_env = "p1", target_feature = "atomics")))]')
edit('thread_local/key/unix.rs','destructor: unsafe extern "C" fn(*mut ffi::c_void),',
     'destructor: Option<unsafe extern "C" fn(*mut ffi::c_void)>,')
for sub in ['thread','sync/futex']:
    (root/sub/'efi64dos.rs').write_text((src/(Path(sub).name+'.rs')).read_text())
    select(sub,'pub use efi64dos::*;')
for sub in ['mutex','condvar','once','rwlock','thread_parking']:
    edit('sync/'+sub+'/mod.rs','target_os = "motor",','target_os = "motor", target_os = "efi64dos",')
for sub in ['alloc','pipe','stdio','args','env','io/error','random','fs','paths']:
    f=src/(Path(sub).name+'.rs')
    (root/sub/'efi64dos.rs').write_text(f.read_text())
    select(sub,'use efi64dos as imp;' if sub in ['alloc','fs','paths'] else 'pub use efi64dos::*;')
edit('args/mod.rs','    target_os = "motor",','    target_os = "motor",\n    target_os = "efi64dos",')
edit('pal/unsupported/common.rs','_sigpipe: u8) {}','_sigpipe: u8) { unsafe { crate::sys::args::init(_argc,_argv) }; }')
edit('pal/unsupported/common.rs','core::intrinsics::abort_immediate();','unsafe extern "C" { fn _exit(code:i32)->!; }\n    unsafe { _exit(134) }')
edit('exit.rs','        target_os = "vexos" => {','''        target_os = "efi64dos" => {
            unsafe extern "C" { fn exit(code:i32)->!; }
            unsafe { exit(code) }
        }
        target_os = "vexos" => {''')
edit('process/unsupported.rs','panic!("no pids on this platform")','unsafe extern "C" { fn getpid()->u32; } unsafe { getpid() }')
edit('env_consts.rs','// The fallback when','''#[cfg(target_os = "efi64dos")]
pub mod os {
    pub const FAMILY: &str = "efi64dos";
    pub const OS: &str = "efi64dos";
    pub const DLL_PREFIX: &str = "lib";
    pub const DLL_SUFFIX: &str = ".dynll";
    pub const DLL_EXTENSION: &str = "dynll";
    pub const EXE_SUFFIX: &str = ".exe";
    pub const EXE_EXTENSION: &str = "exe";
}

// The fallback when''')
clock=(src/'clock.rs').read_text()
base=(root/'time/unsupported.rs').read_text()
(root/'time/efi64dos.rs').write_text(clock+'\n'+base[base.index('#[derive'):].replace('panic!("time not implemented on this platform")','SystemTime(clock(1))'))
select('time','use efi64dos as imp;')
edit('../../../core/src/ffi/primitives.rs','all(target_pointer_width = "64", not(windows))','all(target_pointer_width = "64", not(any(windows, target_os = "efi64dos")))')
edit('../../Cargo.toml','crate-type = ["dylib", "rlib"]','crate-type = ["rlib"]')
edit('random/mod.rs','    target_os = "efi64dos" => {','''    target_os = "efi64dos" => {
        #[allow(dead_code)]
        mod unsupported;''')
edit('random/mod.rs','#[cfg(not(any(', '#[cfg(not(any(\n    target_os = "efi64dos",')

# Reuse the upstream command builder, replacing the unsupported backend.
path=root/'process/unsupported.rs'
s=path.read_text()
start=s.index('pub struct ExitStatus();')
code=s[s.index('#[derive',start):s.index('pub struct Process(!);')]
s=s[:s.rindex('#[derive',0,start)]+code+(src/'process.rs').read_text()+s[s.index('pub struct CommandArgs'): ]
s=s.replace('        unsupported()\n    }\n}', '        self.edos_spawn(_default,_needs_stdin)\n    }\n}',1)
s=s.replace('use crate::sys::unsupported;', '').replace('    unsupported()', '    capture(_cmd)')
s=s.replace('pipe.diverge()', 'Stdio::InheritFile(pipe.0)').replace('match out.diverge() {}', 'drain_pair(out,_stdout,_err,_stderr)')
path.write_text(s)

for sub,file in [('connection','net'),('hostname','hostname')]:
    (root/'net'/sub/'efi64dos.rs').write_text((src/(file+'.rs')).read_text())
    select('net/'+sub,'pub use efi64dos::*;')
(root/'io/is_terminal/efi64dos.rs').write_text((src/'terminal.rs').read_text())
edit('io/mod.rs','mod is_terminal {\n    cfg_select! {','''mod is_terminal {
    cfg_select! {
        target_os = "efi64dos" => {
            mod efi64dos;
            pub use efi64dos::is_terminal;
        }''')

trace='../../../backtrace/src/backtrace/'
(root/trace/'efi64dos.rs').write_text((src/'trace.rs').read_text())
edit(trace+'mod.rs','if #[cfg(miri)] {','''if #[cfg(target_os = "efi64dos")] {
        mod efi64dos;
        use self::efi64dos::trace as trace_imp;
        pub(crate) use self::efi64dos::Frame as FrameImp;
    } else if #[cfg(miri)] {''')
edit('../panic.rs','cfg!(feature = "backtrace")','cfg!(any(feature = "backtrace",target_os="efi64dos"))')

# EFS exposes rooted POSIX paths to userspace. Cargo rejects /... manifests
# when std otherwise requires both a root separator and a drive prefix.
edit('path/unix_like.rs','cfg!(any(unix, target_os = "hermit"', 'cfg!(any(unix, target_os = "efi64dos", target_os = "hermit"')
