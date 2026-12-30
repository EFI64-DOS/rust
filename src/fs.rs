// SPDX-License-Identifier: MIT
pub use super::common::{Dir, ExtraHomeDirs, ExtraMediaDirs, remove_dir_all};
use crate::ffi::{CString, OsString};
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Path, PathBuf};
use crate::sys::time::SystemTime;
use crate::sys::unsupported;

mod c {
    unsafe extern "C" {
        pub fn open(path: *const i8, flags: i32, ...) -> i32;
        pub fn close(fd: i32) -> i32;
        pub fn edos_dup(fd: i32) -> i32;
        pub fn edos_mtime(fd: i32, secs: u64) -> i32;
        pub fn edos_canonical(name: *const i8, buf: *mut i8) -> i32;
        pub fn readlink(name: *const i8, buf: *mut u8, size: usize) -> isize;
        pub fn fchmod(fd: i32, mode: u32) -> i32;
        pub fn ftruncate(fd: i32, length: i64) -> i32;
        pub fn flock(fd: i32, op: i32) -> i32;
        pub fn fsync(fd: i32) -> i32;
        pub fn lseek(fd: i32, off: i64, whence: i32) -> i64;
        pub fn read(fd: i32, buf: *mut u8, len: usize) -> isize;
        pub fn write(fd: i32, buf: *const u8, len: usize) -> isize;
        pub fn mkdir(path: *const i8, mode: u32) -> i32;
        pub fn rmdir(path: *const i8) -> i32;
        pub fn link(from: *const i8, to: *const i8) -> i32;
        pub fn unlink(path: *const i8) -> i32;
        pub fn chmod(path: *const i8, mode: u32) -> i32;
        pub fn rename(src: *const i8, dst: *const i8) -> i32;
        pub fn edos_metadata(
            path: *const i8,
            fd: i32,
            follow: i32,
            mode: *mut u32,
            size: *mut u64,
            modified: *mut u64,
            created: *mut u64,
        ) -> i32;
        pub fn edos_names(path: *const i8, buf: *mut u8, cap: u32) -> i32;
    }
}
fn name(p: &Path) -> io::Result<CString> {
    if p.as_os_str().is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    CString::new(p.as_os_str().as_encoded_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}
fn check(n: i32) -> io::Result<()> {
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn metadata(path: *const i8, fd: i32, follow: bool) -> io::Result<FileAttr> {
    let mut a = FileAttr {
        mode: 0,
        len: 0,
        modified: 0,
        created: 0,
    };
    check(unsafe {
        c::edos_metadata(
            path,
            fd,
            follow as i32,
            &mut a.mode,
            &mut a.len,
            &mut a.modified,
            &mut a.created,
        )
    })?;
    Ok(a)
}
#[derive(Debug, Clone)]
pub struct FileAttr {
    mode: u32,
    len: u64,
    modified: u64,
    created: u64,
}
impl FileAttr {
    pub fn size(&self) -> u64 {
        self.len
    }
    pub fn perm(&self) -> FilePermissions {
        FilePermissions(self.mode & 0o777)
    }
    pub fn file_type(&self) -> FileType {
        FileType(self.mode & 0o170000)
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        crate::sys::time::UNIX_EPOCH
            .checked_add_duration(&crate::time::Duration::from_secs(self.modified))
            .ok_or(io::ErrorKind::InvalidData.into())
    }
    pub fn created(&self) -> io::Result<SystemTime> {
        if self.created == 0 {
            return unsupported();
        }
        crate::sys::time::UNIX_EPOCH
            .checked_add_duration(&crate::time::Duration::from_secs(self.created))
            .ok_or(io::ErrorKind::InvalidData.into())
    }
    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilePermissions(u32);
impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.0 & 0o222 == 0
    }
    pub fn set_readonly(&mut self, on: bool) {
        if on {
            self.0 &= !0o222;
        } else {
            self.0 |= 0o200;
        }
    }
}
#[derive(Clone, Copy, Eq, PartialEq, Debug, Hash)]
pub struct FileType(u32);
impl FileType {
    pub fn is_file(&self) -> bool {
        self.0 == 0o100000
    }
    pub fn is_dir(&self) -> bool {
        self.0 == 0o040000
    }
    pub fn is_symlink(&self) -> bool {
        self.0 == 0o120000
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct FileTimes {
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
}
impl FileTimes {
    pub fn set_modified(&mut self, t: SystemTime) {
        self.modified = Some(t)
    }
    pub fn set_accessed(&mut self, t: SystemTime) {
        self.accessed = Some(t)
    }
}
#[derive(Default, Clone, Debug)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    create: bool,
    truncate: bool,
    new_file: bool,
    pub(super) nofollow: bool,
}
impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn read(&mut self, b: bool) {
        self.read = b
    }
    pub fn write(&mut self, b: bool) {
        self.write = b
    }
    pub fn append(&mut self, b: bool) {
        self.append = b
    }
    pub fn create(&mut self, b: bool) {
        self.create = b
    }
    pub fn truncate(&mut self, b: bool) {
        self.truncate = b
    }
    pub fn create_new(&mut self, b: bool) {
        self.new_file = b
    }
    pub fn nofollow(&mut self, b: bool) {
        self.nofollow = b
    }
}

#[derive(Debug)]
pub struct File(pub(crate) i32);
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            c::close(self.0);
        }
    }
}
impl File {
    fn fd(n: i32) -> io::Result<Self> {
        check(n)?;
        Ok(File(n))
    }
    pub fn open(path: &Path, o: &OpenOptions) -> io::Result<Self> {
        let mut flags = match (o.read, o.write || o.append) {
            (true, true) => 2,
            (false, true) => 1,
            (true, false) if !o.create && !o.truncate && !o.new_file => 0,
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        if o.append && o.truncate && !o.new_file {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if o.nofollow {
            flags |= 0x100000;
        }
        if o.create || o.new_file {
            flags |= 0x200
        }
        if o.new_file {
            flags |= 0x800
        } else if o.truncate {
            flags |= 0x400
        }
        if o.append {
            flags |= 8
        }
        Self::fd(unsafe { c::open(name(path)?.as_ptr(), flags | 0x40000, 0o666i32) })
    }
    pub fn file_attr(&self) -> io::Result<FileAttr> {
        metadata(crate::ptr::null(), self.0, true)
    }
    pub fn fsync(&self) -> io::Result<()> {
        check(unsafe { c::fsync(self.0) })
    }
    pub fn datasync(&self) -> io::Result<()> {
        self.fsync()
    }
    fn flock(&self, mode: i32) -> io::Result<()> {
        check(unsafe { c::flock(self.0, mode) })
    }
    pub fn lock(&self) -> io::Result<()> {
        self.flock(2)
    }
    pub fn lock_shared(&self) -> io::Result<()> {
        self.flock(1)
    }
    pub fn unlock(&self) -> io::Result<()> {
        self.flock(8)
    }
    fn try_flock(&self, mode: i32) -> Result<(), TryLockError> {
        self.flock(mode | 4).map_err(|e| {
            if e.kind() == io::ErrorKind::WouldBlock {
                TryLockError::WouldBlock
            } else {
                TryLockError::Error(e)
            }
        })
    }
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        self.try_flock(2)
    }
    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        self.try_flock(1)
    }
    pub fn truncate(&self, length: u64) -> io::Result<()> {
        check(unsafe {
            c::ftruncate(
                self.0,
                length.try_into().map_err(|_| io::ErrorKind::InvalidInput)?,
            )
        })
    }
    pub fn read(&self, b: &mut [u8]) -> io::Result<usize> {
        let n = unsafe { c::read(self.0, b.as_mut_ptr(), b.len().min(i32::MAX as usize)) };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    pub fn read_vectored(&self, b: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|x| self.read(x), b)
    }
    pub fn read_buf(&self, b: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|x| self.read(x), b)
    }
    pub fn is_read_vectored(&self) -> bool {
        false
    }
    pub fn write(&self, b: &[u8]) -> io::Result<usize> {
        let n = unsafe { c::write(self.0, b.as_ptr(), b.len().min(i32::MAX as usize)) };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    pub fn write_vectored(&self, b: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|x| self.write(x), b)
    }
    pub fn is_write_vectored(&self) -> bool {
        false
    }
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn seek(&self, pos: SeekFrom) -> io::Result<u64> {
        let (n, w) = match pos {
            SeekFrom::Start(n) => (
                i64::try_from(n).map_err(|_| io::ErrorKind::InvalidInput)?,
                0,
            ),
            SeekFrom::Current(n) => (n, 1),
            SeekFrom::End(n) => (n, 2),
        };
        let off = unsafe { c::lseek(self.0, n, w) };
        if off < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(off as u64)
        }
    }
    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(self.file_attr().map(|a| a.size()))
    }
    pub fn tell(&self) -> io::Result<u64> {
        self.seek(SeekFrom::Current(0))
    }
    pub fn duplicate(&self) -> io::Result<Self> {
        Self::fd(unsafe { c::edos_dup(self.0) })
    }
    pub fn set_permissions(&self, perm: FilePermissions) -> io::Result<()> {
        check(unsafe { c::fchmod(self.0, perm.0) })
    }
    pub fn set_times(&self, t: FileTimes) -> io::Result<()> {
        if t.accessed.is_some() {
            return unsupported();
        }
        if let Some(time) = t.modified {
            let secs = time
                .sub_time(&crate::sys::time::UNIX_EPOCH)
                .map_err(|_| io::ErrorKind::InvalidInput)?
                .as_secs();
            check(unsafe { c::edos_mtime(self.0, secs) })?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct DirBuilder;
impl DirBuilder {
    pub fn new() -> Self {
        Self
    }
    pub fn mkdir(&self, p: &Path) -> io::Result<()> {
        check(unsafe { c::mkdir(name(p)?.as_ptr(), 0o777) })
    }
}
#[derive(Debug)]
pub struct ReadDir {
    root: PathBuf,
    names: crate::vec::IntoIter<OsString>,
}
impl ReadDir {
    pub fn dir(&self) -> io::Result<Dir> {
        Dir::open_for_traversal(&self.root)
    }
}
impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;
    fn next(&mut self) -> Option<Self::Item> {
        self.names
            .next()
            .map(|name| Ok(DirEntry(self.root.join(name))))
    }
}
#[derive(Debug)]
pub struct DirEntry(PathBuf);
impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.0.file_name().unwrap().to_owned()
    }
    pub fn metadata(&self) -> io::Result<FileAttr> {
        lstat(&self.0)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.metadata()?.file_type())
    }
}
pub fn readdir(p: &Path) -> io::Result<ReadDir> {
    let mut cap = 32;
    loop {
        let mut buf = vec![0u8; cap * 256];
        let n = unsafe { c::edos_names(name(p)?.as_ptr(), buf.as_mut_ptr(), cap as u32) };
        check(n)?;
        if n as usize == cap {
            if cap >= 1024 {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            cap *= 2;
            continue;
        }
        let mut entries = Vec::new();
        for slot in buf.chunks_exact(256).take(n as usize) {
            let bytes = &slot[..slot.iter().position(|x| *x == 0).unwrap_or(256)];
            if !bytes.is_empty() && bytes != b"." && bytes != b".." && !bytes.contains(&b'/') {
                entries.push(unsafe { OsString::from_encoded_bytes_unchecked(bytes.to_vec()) });
            }
        }
        return Ok(ReadDir {
            root: p.into(),
            names: entries.into_iter(),
        });
    }
}
pub fn stat(p: &Path) -> io::Result<FileAttr> {
    metadata(name(p)?.as_ptr(), -1, true)
}
pub fn lstat(p: &Path) -> io::Result<FileAttr> {
    metadata(name(p)?.as_ptr(), -1, false)
}
pub fn exists(p: &Path) -> io::Result<bool> {
    match stat(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn unlink(p: &Path) -> io::Result<()> {
    check(unsafe { c::unlink(name(p)?.as_ptr()) })
}
pub fn rmdir(p: &Path) -> io::Result<()> {
    check(unsafe { c::rmdir(name(p)?.as_ptr()) })
}
pub fn rename(a: &Path, b: &Path) -> io::Result<()> {
    check(unsafe { c::rename(name(a)?.as_ptr(), name(b)?.as_ptr()) })
}
pub fn set_perm(p: &Path, perm: FilePermissions) -> io::Result<()> {
    check(unsafe { c::chmod(name(p)?.as_ptr(), perm.0) })
}
pub fn copy(a: &Path, b: &Path) -> io::Result<u64> {
    let mut src = crate::fs::File::open(a)?;
    if !src.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dst = crate::fs::File::create(b)?;
    let n = io::copy(&mut src, &mut dst)?;
    match dst.set_permissions(src.metadata()?.permissions()) {
        Err(e) if e.kind() != io::ErrorKind::Unsupported => return Err(e),
        _ => Ok(n),
    }
}
pub fn rename_noreplace(_: &Path, _: &Path) -> io::Result<()> {
    unsupported()
}
pub fn set_perm_nofollow(_: &Path, _: FilePermissions) -> io::Result<()> {
    unsupported()
}
pub fn set_times(path: &Path, t: FileTimes) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    File::open(path, &opts)?.set_times(t)
}
pub fn set_times_nofollow(_: &Path, _: FileTimes) -> io::Result<()> {
    unsupported()
}
pub fn readlink(path: &Path) -> io::Result<PathBuf> {
    let mut buf = [0; 264];
    let n = unsafe { c::readlink(name(path)?.as_ptr(), buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OsString::from_encoded_bytes_unchecked(buf[..n as usize].to_vec()) }.into())
}
pub fn symlink(_: &Path, _: &Path) -> io::Result<()> {
    unsupported()
}
pub fn link(src: &Path, dst: &Path) -> io::Result<()> {
    check(unsafe { c::link(name(src)?.as_ptr(), name(dst)?.as_ptr()) })
}
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    let mut buf = [0; 264];
    check(unsafe { c::edos_canonical(name(path)?.as_ptr(), buf.as_mut_ptr()) })?;
    Ok(unsafe {
        OsString::from_encoded_bytes_unchecked(
            crate::ffi::CStr::from_ptr(buf.as_ptr()).to_bytes().to_vec(),
        )
    }
    .into())
}
