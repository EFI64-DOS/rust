// SPDX-License-Identifier: MIT
use crate::io;
unsafe extern "C" {
    fn read(fd: i32, buf: *mut u8, len: usize) -> isize;
    fn write(fd: i32, buf: *const u8, len: usize) -> isize;
}
fn result(rc: isize) -> io::Result<usize> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc as usize)
    }
}
pub struct Stdin;
impl Stdin {
    pub const fn new() -> Self {
        Self
    }
}
impl io::Read for Stdin {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        result(unsafe { read(0, b.as_mut_ptr(), b.len()) })
    }
}
macro_rules! output {
    ($name:ident,$fd:literal) => {
        pub struct $name;
        impl $name {
            pub const fn new() -> Self {
                Self
            }
        }
        impl io::Write for $name {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                result(unsafe { write($fd, b.as_ptr(), b.len()) })
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
    };
}
output!(Stdout, 1);
output!(Stderr, 2);
pub const STDIN_BUF_SIZE: usize = 4096;
pub fn is_ebadf(err: &io::Error) -> bool {
    err.raw_os_error() == Some(9)
}
pub fn panic_output() -> Option<Stderr> {
    Some(Stderr)
}
