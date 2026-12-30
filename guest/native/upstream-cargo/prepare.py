# SPDX-License-Identifier: MIT
"""Port a private copy of the pinned Cargo sources and registry dependencies."""
import os
import re
import shutil
import sys
from pathlib import Path
here=Path(__file__).resolve().parent
src,out=map(lambda p:Path(p).resolve(),sys.argv[1:3])
if src == out or src in out.parents or (out / '.git').exists():
    sys.exit("Use a private Cargo build directory outside the source tree")
out.mkdir(parents=True,exist_ok=True)
registry=Path(os.getenv('CARGO_HOME',Path.home()/'.cargo'))/'registry/src'
def write(path,data):
    if not path.exists() or path.read_text()!=data:
        path.write_text(data)
def change(file,*pairs):
    text=(src/file).read_text()
    for a,b in pairs:
        if a not in text:raise ValueError((file,a))
        text=text.replace(a,b)
    write(out/file,text)
if not (out/'Cargo.toml').exists():
    shutil.copytree(src,out,dirs_exist_ok=True)
patches='\n[patch.crates-io]\n'
def dep(name,version):
    global patches
    d=out.parent/(name+'-'+version)
    if not d.exists():
        package = next(registry.glob('*/' + d.name), None)
        if package is None:
            sys.exit(f"Missing {d.name}. Bootstrap once without --offline.")
        shutil.copytree(package, d)
    patches+=f'{name} = {{path="../{d.name}"}}\n'
    return d/'src/lib.rs'
p=dep('url','2.5.8')
s=p.read_text()
if 'efi64dos' not in s:write(p,s.replace('target_os = "wasi"', 'any(target_os = "wasi",target_os="efi64dos")'))
p=dep('home','0.5.12')
write(p,p.read_text().replace('#[cfg(unix)]','#[cfg(any(unix,target_os="efi64dos"))]').replace('std::env::home_dir()', 'std::env::var_os("HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from("/")))'))
p=dep('is_executable','1.0.6')
if 'efi64dos' not in p.read_text():write(p,p.read_text()+"""
#[cfg(target_os="efi64dos")]
impl IsExecutable for std::path::Path {
    fn is_executable(&self)->bool {
        self.is_file() && self.extension().is_some_and(|s|s.eq_ignore_ascii_case("exe"))
    }
}
""")
p=dep('filetime','0.2.29')
write(p,p.read_text().replace('if #[cfg(target_os = "redox")] {','if #[cfg(target_os = "efi64dos")] { mod edos; use edos as imp; } else if #[cfg(any(target_os = "redox"))] {'))
write(p.parent/'edos.rs',(here/'filetime.rs').read_text())
s=(src/'Cargo.toml').read_text()
s=re.sub(r'^(curl|curl-sys|git2|git2-curl|libgit2-sys|gix)(\.workspace| = \{ workspace).*\n','',s,flags=re.M)
s=re.sub(r'^(vendored-libgit2|all-static|http-transport-curl|http-transport-reqwest) = .*',r'\1 = []',s,flags=re.M)
s=s.replace('blake3.workspace = true','blake3 = { workspace = true, features=["pure"] }')
change('credential/cargo-credential/src/stdio.rs',('    let open_write =', '''    #[cfg(target_os="efi64dos")]
    {
        return Err(Error::new(std::io::ErrorKind::Unsupported,"interactive credential helpers unavailable"));
    }
    #[cfg(not(target_os="efi64dos"))]
    {
    let open_write ='''),('    Ok(f())','    Ok(f())\n    }'))
tar=dep('tar','0.4.46').parent
for name in ['header','entry']:
    p=tar/(name+'.rs')
    text=p.read_text()
    if 'efi64dos' not in text:
        text=text.replace('target_arch = "wasm32"', 'any(target_arch = "wasm32",target_os="efi64dos")')
        if name=='entry':
            i=text.rindex('fn _set_perms(')
            j=text.index('Err(io::Error::new',i)
            end=text.index('\n',j)
            text=text[:j]+'''unsafe extern "C" { fn chmod(p:*const i8,m:u32)->i32; }
            let path=std::ffi::CString::new(dst.as_os_str().as_encoded_bytes())?;
            if unsafe { chmod(path.as_ptr(),mode & 0o777 & !mask) } != 0 {
                return Err(io::Error::last_os_error())
            }
            Ok(())'''+text[end:]
        write(p,text)
util='crates/cargo-util/src/'
change(util+'paths.rs',
       # EFS flushes file contents by pathname. Finish the write and close
       # the descriptor before atomically replacing the manifest.
       ('    tmp.persist(path)?;', '''    tmp.as_file().sync_all()?;
    tmp.into_temp_path().persist(path)?;'''),
       ('    let mut tmp = TempFileBuilder::new()', '''    #[cfg(target_os="efi64dos")]
    let perms = path.metadata().ok().map(|m|m.permissions());
    let mut tmp = TempFileBuilder::new()'''),
       ('#[cfg(unix)]\n    if let Some(perms) = perms', '#[cfg(any(unix,target_os="efi64dos"))]\n    if let Some(perms) = perms'),('#[cfg(windows)]\n    {\n        match path.as_os_str()', '#[cfg(any(windows,target_os="efi64dos"))]\n    {\n        match path.as_os_str()'),('#[cfg(windows)]\n    {\n        use std::str;', '#[cfg(any(windows,target_os="efi64dos"))]\n    {\n        use std::str;'),('        symlink(src, dst)','''        #[cfg(target_os="efi64dos")]
        fn symlink(src:&Path,dst:&Path)->std::io::Result<()> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
        symlink(src, dst)'''))
change(util+'process_error.rs',('    return status_to_string(status);','''    #[cfg(target_os="efi64dos")]
    fn status_to_string(status:ExitStatus)->String{status.to_string()}
    return status_to_string(status);'''))
write(out/(util+'process_builder.rs'),(src/(util+'process_builder.rs')).read_text().replace(
    '        if let Some(ref c) = self.jobserver {',
    '        #[cfg(not(target_os="efi64dos"))]\n        if let Some(ref c) = self.jobserver {')+'''
#[cfg(target_os="efi64dos")]
mod imp {
    use super::ProcessBuilder;
    pub fn exec_replace(b:&ProcessBuilder)->anyhow::Result<()>{b.exec()}
    pub fn command_line_too_big(e:&std::io::Error)->bool{e.raw_os_error()==Some(7)}
    pub fn wait_with_peak_rss(mut child:std::process::Child)->std::io::Result<(std::process::ExitStatus,Option<u64>)>{Ok((child.wait()?,None))}
}''')
write(out/(util+'read2.rs'),(here/'read2.rs').read_text())
change('crates/cargo-util-terminal/src/shell.rs',('#[cfg(unix)]\nmod imp {','''#[cfg(any(unix,target_os="efi64dos"))]
mod imp {
    #[cfg(target_os="efi64dos")]
    mod libc {
        #[repr(C)] pub struct winsize { pub row:u16,pub ws_col:u16,pub x:u16,pub y:u16 }
        pub const STDERR_FILENO:i32=2;
        pub const TIOCGWINSZ:u32=0x5413;
        unsafe extern "C" {pub fn ioctl(fd:i32,req:u64,...)->i32;}
    }'''))
def cut(text,a,b,insert=''):
    i=text.index(a)
    return text[:i]+insert+text[text.index(b,i+len(a)):]
def patch(file,func):
    write(out/('src/'+file),func((src/('src/'+file)).read_text()))
def block(text,sig,body):
    i=text.index('{',text.index(sig))
    level=1
    for j in range(i+1,len(text)):
        level+=(text[j]=='{')-(text[j]=='}')
        if not level:return text[:i+1]+body+text[j:]
    raise ValueError(sig)
patch('context/mod.rs',lambda t:cut(t,'            let curl_v =','            Ok(http)','            http.multiplexing = Some(false);\n'))
patch('util/errors.rs',lambda t:cut(t,'    pub fn new_from_handle','    pub fn new_from_response').replace('use curl::easy::Easy;',''))
patch('util/network/retry.rs',lambda t:cut(cut(t,'    fn maybe_spurious_curl','    if let Some(not_200)','    if matches!(err.downcast_ref::<http_async::Error>(),Some(http_async::Error::Transport(_))) {return true;}\n'),'    if let Some(err) = err.downcast_ref::<crate::sources::git::','    if let Some(err) = err.downcast_ref::<GitCliError>'))
patch('util/network/proxy.rs',lambda t:cut(t,'    git2::Config::','\n}', '    None'))
write(out/'src/util/network/http.rs',(here/'config.rs').read_text())
patch('util/network/http_async.rs',lambda t:(here/'http.rs').read_text()+t[t.index('/// Additional fields on an'):t.index('/// Splits HTTP')])
change('src/sources/registry/mod.rs',('mod git_remote;',''),('assert!(source_id.is_remote_registry());','''assert!(source_id.is_remote_registry());
        // SourceConfigMap also opens the original registry to compare checksum
        // capabilities. Keep Cargo's canonical git ID in the lockfile.
        let source_id = if source_id.is_crates_io() && !source_id.is_sparse() {
            SourceId::crates_io_maybe_sparse_http(gctx)?
        } else { source_id };'''),('Box::new(git_remote::GitRegistry::new(source_id, gctx, &name)) as Box<_>','anyhow::bail!("Use a sparse HTTPS registry on EFI64-DOS")'))
def without_git(t):
    t=re.sub('^use gix::.*\n','',t,flags=re.M)
    t=re.sub('impl From<gix::.*?\n}\n','',t,flags=re.S)
    t=cut(t,'    let git_repo =','    let mut exclude_builder').replace('no_include_option && git_repo.is_none()', 'no_include_option')
    t=cut(t,'    // Attempt Git-prepopulate','    let mut ret')
    return cut(t,'/// Returns [`Some(gix::','fn list_files_walk(')
patch('sources/path.rs',without_git)
patch('ops/cargo_fix/mod.rs',lambda t:block(t,'fn git_dirty_and_staged_files','''
    if !path.ancestors().any(|p|p.join(".git").exists()) {return Ok(Default::default())}
    let output=std::process::Command::new("/usr/bin/git.exe").current_dir(path)
        .args(["status","--porcelain=v1","--no-renames","-z"]).output()?;
    anyhow::ensure!(output.status.success(),"git status failed");
    let mut dirty=Vec::new();
    let mut staged=Vec::new();
    for row in output.stdout.split(|b|*b==0).filter(|r|r.len()>3) {
        let name=String::from_utf8_lossy(&row[3..]).into_owned();
        if row[1]!=b' ' {dirty.push(name)}
        else if row[0]!=b' ' {staged.push(name)}
    }
    Ok((dirty,staged))
'''))
patch('ops/cargo_package/vcs.rs',lambda t:'''use serde::Serialize;
use crate::ops::PackageOpts;
use crate::sources::PathEntry;
use crate::workspace::{Package,Workspace};
use crate::CargoResult;
'''+t[t.index('/// Represents the VCS'):t.index('    let gctx = ws.gctx();')]+'''    if !p.root().ancestors().any(|d|d.join(".git").exists()) {return Ok(None)}
    let git=|args:&[&str]| -> CargoResult<String> {
        let out=std::process::Command::new("/usr/bin/git.exe").current_dir(p.root()).args(args).output()?;
        anyhow::ensure!(out.status.success(),"git {:?} failed",args);
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    };
    let dirty=!git(&["status","--porcelain","--","."])?.is_empty();
    anyhow::ensure!(!dirty || opts.allow_dirty,"uncommitted changes in package directory");
    let sha1=git(&["rev-parse","--verify","HEAD"])?;
    let path_in_vcs=git(&["rev-parse","--show-prefix"])?.trim_end_matches('/').to_owned();
    Ok(Some(VcsInfo{git:GitVcsInfo{sha1,dirty},path_in_vcs}))
}''')
patch('util/vcs.rs',lambda t:cut(block(t,'fn in_git_repo','path.ancestors().any(|p|p.join(".git").exists())'),'        git2::Repository::init','impl HgRepo', '''        ProcessBuilder::new("/usr/bin/git.exe").arg("init").arg("-q").arg("--").arg(path).exec()?;
        Ok(GitRepo)
    }
}
'''))
change('src/util/job.rs',('#[cfg(unix)]\nmod imp', '#[cfg(target_os="efi64dos")]\nmod imp {pub type Setup=();pub unsafe fn setup()->Option<()>{None}}\n#[cfg(unix)]\nmod imp'))
change('src/util/flock.rs',('#[cfg(unix)]\nfn error_unsupported','#[cfg(target_os="efi64dos")]\nfn error_unsupported(e:&std::io::Error)->bool{e.kind()==std::io::ErrorKind::Unsupported}\n#[cfg(unix)]\nfn error_unsupported'))
change('src/ops/cargo_clean.rs',('impl FileId {','impl FileId {\n    #[cfg(target_os="efi64dos")]\n    fn new_with_link_count(_: &fs::Metadata,_:&Path)->Option<(Self,u64)>{None}'))
patch('bin/cargo/cli.rs',lambda t:re.sub('fn add_(libgit2|curl)\\(.*?\n}\n','',t,flags=re.S).replace('os_info::get()', '"EFI64-DOS (64-bit)"').replace('        super::init_git();','').replace('        add_libgit2(&mut version_string);','').replace('        add_curl(&mut version_string);',''))
change('src/compiler/shared_storage.rs',('    cfg_select! {\n        unix =>', '    cfg_select! {\n        target_os="efi64dos" => { Ok(false) }\n        unix =>'))
patch('bin/cargo/main.rs',lambda t:t.split('/// Initialize libgit2.')[0].replace('#[cfg(windows)]\nfn is_executable','#[cfg(any(windows,target_os="efi64dos"))]\nfn is_executable'))
patch('../build.rs',lambda t:t.replace('fn main() {','''fn main() {
    println!("cargo:rustc-link-arg={}",std::env::var("EDOS_SQLITE").unwrap());
    println!("cargo:rerun-if-env-changed=EDOS_SQLITE");
    println!("cargo:rerun-if-changed={}",std::env::var("EDOS_SQLITE").unwrap());'''))
# EFS stores mtime but no separate access time.
entry=tar/'entry.rs'
write(entry,entry.read_text().replace('set_file_handle_times(&f, Some(mtime), Some(mtime))','set_file_handle_times(&f, None, Some(mtime))'))
# rand uses getrandom even on retry paths. QEMU may expose no usable RDRAND.
random=dep('getrandom','0.4.3').parent
p=random/'backends.rs'
if 'mod edos;' not in p.read_text():
    write(p,p.read_text().replace('cfg_if! {','''cfg_if! {
    if #[cfg(target_os="efi64dos")] {
        mod edos;
        pub use edos::*;
    } else''',1))
write(random/'backends/edos.rs',(here/'random.rs').read_text())
# Cargo add/remove rewrite manifests using NamedTempFile::persist.
temp = dep("tempfile","3.27.0").parent / "file/imp/other.rs"
base = next(registry.glob("*/tempfile-3.27.0/src/file/imp/other.rs")).read_text()
base = block(base, "pub fn create_named(", '''
    let f = _open_options.read(true).write(true).create_new(true).open(_path)?;
    if let Some(perms) = _permissions { f.set_permissions(perms.clone())?; }
    Ok(f)
''')
base = block(base, "pub fn persist(", '''
    if !_overwrite { return Err(io::ErrorKind::Unsupported.into()); }
    std::fs::rename(_old_path, _new_path)
''')
base = block(base, "pub fn keep(", "Ok(())")
write(temp,base)
write(out/'Cargo.toml',s+patches)
p=random/'error.rs'
if 'target_os="efi64dos"' not in p.read_text():
    write(p,p.read_text().replace('getrandom_backend = "rdrand"', 'all(getrandom_backend = "rdrand",not(target_os="efi64dos"))'))

# Retain the upstream source implementation and cache tracking. Substitute
# the native git.exe for libgit2 / gix in the fetch and checkout paths.
for name in ('src/ops/cargo_new.rs','src/sources/mod.rs','src/workspace/source_id.rs','src/ops/cargo_install.rs','src/ops/cargo_add/mod.rs'):
    write(out/name,(src/name).read_text())
write(out/'src/sources/git/mod.rs','mod source;\npub use source::GitSource;\n')
def git_source(t):
    t=re.sub('^use crate::sources::git::utils::.*\n','',t,flags=re.M)
    t=cut(t,'    /// The git remote','    /// The unique identifier')
    t=cut(t,'        let remote = GitRemote::','        let ident = ident_shallow(')
    t=cut(t,'            remote,','            source_id: RefCell')
    t=cut(t,'    /// Fetch and return','    fn update(&self)',(here/'git.rs').read_text())
    t=cut(t,'        let (db, actual_rev)','        let source_id = self', '''        let db = self.gctx.git_db_path().join(&self.ident).into_path_unlocked();
        let (actual_rev,checkout_path) = self.materialize(&db)?;
        let short_id = actual_rev.clone();
''')
    t=cut(t,'        self.locked_rev.replace','        self.path_source.borrow().as_ref().unwrap().load()')
    t=cut(t,'/// Indicates a [Git revision]','/// Create an identifier from a URL')
    t=cut(t,'        match &*self.locked_rev.borrow()', '\n    }\n}', '        Ok(())')
    t=t.replace('id, self.remote','id, self.url()')
    return block(t,'fn fingerprint(', 'Ok(self.source_id().precise_git_fragment().unwrap().to_owned())')
patch('sources/git/source.rs',git_source)
