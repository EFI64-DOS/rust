// SPDX-License-Identifier: MIT
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::sys::fs::File;
#[derive(Debug)]
pub struct Pipe(pub(crate) File);
pub fn pipe() -> io::Result<(Pipe, Pipe)> {
    unsafe extern "C" {
        fn edos_pipe(pair: *mut i32) -> i32;
    }
    let mut pair = [0; 2];
    if unsafe { edos_pipe(pair.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((Pipe(File(pair[0])), Pipe(File(pair[1]))))
}
impl Pipe {
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.duplicate().map(Pipe)
    }
    pub fn read(&self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b)
    }
    pub fn read_buf(&self, b: BorrowedCursor<'_, u8>) -> io::Result<()> {
        self.0.read_buf(b)
    }
    pub fn read_vectored(&self, b: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        self.0.read_vectored(b)
    }
    pub fn is_read_vectored(&self) -> bool {
        self.0.is_read_vectored()
    }
    pub fn write(&self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    pub fn write_vectored(&self, b: &[IoSlice<'_>]) -> io::Result<usize> {
        self.0.write_vectored(b)
    }
    pub fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }
    pub fn read_to_end(&self, b: &mut Vec<u8>) -> io::Result<usize> {
        let start = b.len();
        while self.drain(b)? {}
        Ok(b.len() - start)
    }
    pub fn drain(&self, b: &mut Vec<u8>) -> io::Result<bool> {
        let mut buf = [0; 4096];
        loop {
            match self.read(&mut buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                Ok(n) => {
                    b.extend_from_slice(&buf[..n]);
                    return Ok(n != 0);
                }
            }
        }
    }
}
