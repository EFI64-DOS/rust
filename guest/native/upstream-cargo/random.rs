// SPDX-License-Identifier: MIT
extern crate std;
use crate::Error;
pub use crate::util::{inner_u32, inner_u64};
use std::io::Read;
pub fn fill_inner(dest: &mut [core::mem::MaybeUninit<u8>]) -> Result<(), Error> {
    let mut f = std::fs::File::open("/dev/urandom").map_err(|_| Error::new_custom(1))?;
    let mut buf = [0; 256];
    for part in dest.chunks_mut(buf.len()) {
        f.read_exact(&mut buf[..part.len()])
            .map_err(|_| Error::new_custom(2))?;
        for (dst, byte) in part.iter_mut().zip(buf.iter()) {
            dst.write(*byte);
        }
    }
    Ok(())
}
