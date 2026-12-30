// SPDX-License-Identifier: MIT
use crate::{sync::atomic::Atomic, time::Duration};
pub type Primitive = u32;
pub type SmallPrimitive = u32;
pub type Futex = Atomic<u32>;
pub type SmallFutex = Futex;
unsafe extern "C" {
    fn edos_wait(addr: *mut u32, value: u32, ns: u64) -> i32;
    fn edos_wake(addr: *mut u32, count: i32) -> i32;
}
pub fn futex_wait(word: &Futex, expected: u32, timeout: Option<Duration>) -> bool {
    let ns = timeout.map_or(u64::MAX, |d| d.as_nanos().min(i64::MAX as u128) as u64);
    unsafe { edos_wait(word.as_ptr(), expected, ns) != 0 }
}
pub fn futex_wake(word: &Futex) -> bool {
    unsafe { edos_wake(word.as_ptr(), 1) > 0 }
}
pub fn futex_wake_all(word: &Futex) {
    unsafe {
        edos_wake(word.as_ptr(), i32::MAX);
    }
}
