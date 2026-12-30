// SPDX-License-Identifier: MIT
use crate::ffi::{CStr, CString, OsStr, OsString};
use crate::path::{Path, PathBuf};
use crate::{fmt, io};
pub fn getcwd() -> io::Result<PathBuf> {
    unsafe extern "C" {
        fn getcwd(buf: *mut i8, size: usize) -> *mut i8;
    }
    let mut buf = [0i8; 256];
    unsafe {
        if getcwd(buf.as_mut_ptr(), buf.len()).is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(
            OsString::from_encoded_bytes_unchecked(
                CStr::from_ptr(buf.as_ptr()).to_bytes().to_vec(),
            )
            .into(),
        )
    }
}
pub fn chdir(p: &Path) -> io::Result<()> {
    unsafe extern "C" {
        fn chdir(p: *const i8) -> i32;
    }
    let path =
        CString::new(p.as_os_str().as_encoded_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
    if unsafe { chdir(path.as_ptr()) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub fn home_dir() -> Option<PathBuf> {
    crate::env::var_os("HOME").map(PathBuf::from)
}
pub fn temp_dir() -> PathBuf {
    crate::env::var_os("TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}
pub fn current_exe() -> io::Result<PathBuf> {
    crate::fs::read_link("/proc/self/exe")
}
pub type SplitPathsRef<'a> = crate::vec::IntoIter<&'a Path>;
pub struct SplitPaths<'a>(SplitPathsRef<'a>);
impl Iterator for SplitPaths<'_> {
    type Item = PathBuf;
    fn next(&mut self) -> Option<PathBuf> {
        self.0.next().map(Path::to_path_buf)
    }
}
pub fn split_paths_ref(s: &OsStr) -> Option<SplitPathsRef<'_>> {
    let paths: Vec<_> = s
        .as_encoded_bytes()
        .split(|&b| b == b':')
        .map(|p| Path::new(unsafe { OsStr::from_encoded_bytes_unchecked(p) }))
        .collect();
    Some(paths.into_iter())
}
pub fn split_paths(s: &OsStr) -> SplitPaths<'_> {
    SplitPaths(split_paths_ref(s).unwrap())
}
#[derive(Debug)]
pub struct JoinPathsError;
impl fmt::Display for JoinPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("path contains a colon")
    }
}
impl crate::error::Error for JoinPathsError {}
pub fn join_paths<I: Iterator<Item = T>, T: AsRef<OsStr>>(
    paths: I,
) -> Result<OsString, JoinPathsError> {
    let mut result = OsString::new();
    for (i, path) in paths.enumerate() {
        if path.as_ref().as_encoded_bytes().contains(&b':') {
            return Err(JoinPathsError);
        }
        if i > 0 {
            result.push(":");
        }
        result.push(path.as_ref());
    }
    Ok(result)
}
