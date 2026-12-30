// SPDX-License-Identifier: MIT
use crate::{
    ffi::{CStr, OsString},
    io,
};
pub fn hostname() -> io::Result<OsString> {
    unsafe extern "C" {
        fn gethostname(buf: *mut i8, len: usize) -> i32;
    }
    let mut buf = [0; 256];
    if unsafe { gethostname(buf.as_mut_ptr(), buf.len()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe {
        OsString::from_encoded_bytes_unchecked(CStr::from_ptr(buf.as_ptr()).to_bytes().to_vec())
    })
}
