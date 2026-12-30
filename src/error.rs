// SPDX-License-Identifier: MIT
use crate::{ffi::CStr, fmt, io::ErrorKind};
unsafe extern "C" {
    fn __errno_location() -> *mut i32;
    fn strerror(code: i32) -> *const i8;
}
pub fn errno() -> i32 {
    unsafe { *__errno_location() }
}
pub fn is_interrupted(code: i32) -> bool {
    code == 4
}
pub fn decode_error_kind(code: i32) -> ErrorKind {
    use ErrorKind::*;
    match code {
        1 | 13 => PermissionDenied,
        2 => NotFound,
        4 => Interrupted,
        11 => WouldBlock,
        12 => OutOfMemory,
        17 => AlreadyExists,
        20 => NotADirectory,
        21 => IsADirectory,
        22 => InvalidInput,
        28 => StorageFull,
        32 => BrokenPipe,
        90 => DirectoryNotEmpty,
        104 => ConnectionReset,
        111 => ConnectionRefused,
        112 => AddrInUse,
        113 => ConnectionAborted,
        114 => NetworkUnreachable,
        115 => NetworkDown,
        116 => TimedOut,
        118 => HostUnreachable,
        125 => AddrNotAvailable,
        128 => NotConnected,
        134 => Unsupported,
        _ => Uncategorized,
    }
}
pub fn format_error(code: i32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let ptr = unsafe { strerror(code) };
    if ptr.is_null() {
        return write!(f, "OS error {code}");
    }
    f.write_str(&unsafe { CStr::from_ptr(ptr) }.to_string_lossy())
}
