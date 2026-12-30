// SPDX-License-Identifier: MIT
pub use super::common::Args;
use crate::ffi::{CStr, OsString};
static mut ARGV: *const *const u8 = crate::ptr::null();
static mut ARGC: usize = 0;
pub unsafe fn init(n: isize, ptr: *const *const u8) {
    unsafe {
        ARGV = ptr;
        ARGC = n.max(0) as usize;
    }
}
pub fn args() -> Args {
    let items = (0..unsafe { ARGC }).map(|i| unsafe {
        let bytes = CStr::from_ptr((*ARGV.add(i)).cast()).to_bytes();
        OsString::from_encoded_bytes_unchecked(bytes.to_vec())
    });
    Args::new(items.collect())
}
