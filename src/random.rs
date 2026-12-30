// SPDX-License-Identifier: MIT
use crate::io::{self, Read};

fn device(buf: &mut [u8]) -> io::Result<()> {
    crate::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf))
}

pub fn fill_bytes(buf: &mut [u8]) {
    device(buf).expect("EFI64-DOS random device unavailable");
}

// The default QEMU CPU has no RDRAND. Only hash tables may use Rust's
// no-entropy fallback. Do not expose it through the random byte API.
pub fn hashmap_random_keys() -> (u64, u64) {
    let mut buf = [0u8; 16];
    if device(&mut buf).is_err() {
        return super::unsupported::hashmap_random_keys();
    }
    (
        u64::from_ne_bytes(buf[..8].try_into().unwrap()),
        u64::from_ne_bytes(buf[8..].try_into().unwrap()),
    )
}
