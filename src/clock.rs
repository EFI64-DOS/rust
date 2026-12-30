// SPDX-License-Identifier: MIT
use crate::time::{Duration, Instant};
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i32,
    pad: i32,
}
unsafe extern "C" {
    fn clock_gettime(id: i32, ts: *mut Timespec) -> i32;
}
fn clock(id: i32) -> Duration {
    let mut ts = Timespec {
        sec: 0,
        nsec: 0,
        pad: 0,
    };
    assert_eq!(unsafe { clock_gettime(id, &mut ts) }, 0);
    Duration::new(ts.sec as u64, ts.nsec as u32)
}
pub fn now() -> Instant {
    let d = clock(4);
    Instant {
        secs: d.as_secs() as i64,
        nanos: core::num::niche_types::Nanoseconds::new(d.subsec_nanos()).unwrap(),
    }
}
