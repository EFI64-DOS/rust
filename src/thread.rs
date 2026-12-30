// SPDX-License-Identifier: MIT
use crate::{ffi::CStr, io, num::NonZero, thread::ThreadInit, time::Duration};

unsafe extern "C" {
    fn edos_thread_new(
        out: *mut usize,
        stack: usize,
        run: extern "C" fn(*mut u8) -> *mut u8,
        data: *mut u8,
    ) -> i32;
    fn pthread_join(thread: usize, result: *mut *mut u8) -> i32;
    fn pthread_detach(thread: usize) -> i32;
    fn pthread_self() -> usize;
    fn pthread_setname_np(thread: usize, name: *const i8) -> i32;
    fn gettid() -> i32;
    fn sched_yield() -> i32;
    fn edos_parallelism() -> usize;
    fn edos_sleep(sec: u64, nanos: u32);
}

pub const DEFAULT_MIN_STACK_SIZE: usize = 2 << 20;
pub struct Thread(usize);

impl Thread {
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Self> {
        extern "C" fn start(data: *mut u8) -> *mut u8 {
            let init = unsafe { Box::from_raw(data.cast::<ThreadInit>()) };
            let run = init.init();
            run();
            crate::ptr::null_mut()
        }
        let mut handle = 0;
        let data = Box::into_raw(init);
        let err = unsafe { edos_thread_new(&mut handle, stack, start, data.cast()) };
        if err != 0 {
            unsafe { drop(Box::from_raw(data)) };
            return Err(io::Error::from_raw_os_error(err));
        }
        Ok(Self(handle))
    }
    pub fn join(self) {
        let rc = unsafe { pthread_join(self.0, crate::ptr::null_mut()) };
        if rc != 0 {
            rtabort!("pthread_join failed: {rc}");
        }
        crate::mem::forget(self);
    }
}
impl Drop for Thread {
    fn drop(&mut self) {
        unsafe {
            pthread_detach(self.0);
        }
    }
}
pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    NonZero::new(unsafe { edos_parallelism() }).ok_or_else(io::Error::last_os_error)
}
pub fn current_os_id() -> Option<u64> {
    Some(unsafe { gettid() } as u64)
}
pub fn yield_now() {
    unsafe {
        sched_yield();
    }
}
pub fn set_name(name: &CStr) {
    unsafe {
        pthread_setname_np(pthread_self(), name.as_ptr());
    }
}
pub fn sleep(dur: Duration) {
    unsafe {
        edos_sleep(dur.as_secs(), dur.subsec_nanos());
    }
}
