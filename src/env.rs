// SPDX-License-Identifier: MIT
use crate::ffi::{CStr, CString, OsStr, OsString};
use crate::io;
static ENV_LOCK: crate::sync::RwLock<()> = crate::sync::RwLock::new(());
pub type Env = crate::vec::IntoIter<(OsString, OsString)>;
unsafe extern "C" {
    static mut environ: *const *const i8;
    #[link_name = "setenv"]
    fn set(k: *const i8, v: *const i8, overwrite: i32) -> i32;
    #[link_name = "unsetenv"]
    fn unset(k: *const i8) -> i32;
}
pub fn env() -> Env {
    let _guard = ENV_LOCK.read().unwrap();
    let mut vars = Vec::new();
    unsafe {
        let mut p = environ;
        while !p.is_null() && !(*p).is_null() {
            let entry = CStr::from_ptr(*p).to_bytes();
            if let Some(i) = entry.iter().position(|&c| c == b'=') {
                vars.push((
                    OsString::from_encoded_bytes_unchecked(entry[..i].to_vec()),
                    OsString::from_encoded_bytes_unchecked(entry[i + 1..].to_vec()),
                ));
            }
            p = p.add(1);
        }
    }
    vars.into_iter()
}
pub fn getenv(k: &OsStr) -> Option<OsString> {
    env().find(|(key, _)| key == k).map(|(_, v)| v)
}
fn value(v: &OsStr) -> io::Result<CString> {
    CString::new(v.as_encoded_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}
pub unsafe fn setenv(k: &OsStr, v: &OsStr) -> io::Result<()> {
    let _guard = ENV_LOCK.write().unwrap();
    if unsafe { set(value(k)?.as_ptr(), value(v)?.as_ptr(), 1) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
pub unsafe fn unsetenv(k: &OsStr) -> io::Result<()> {
    let _guard = ENV_LOCK.write().unwrap();
    if unsafe { unset(value(k)?.as_ptr()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
