// SPDX-License-Identifier: MIT
use core::ffi::c_void;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Frame {
    ip: usize,
    sp: usize,
    start: usize,
}

impl Frame {
    pub fn ip(&self) -> *mut c_void {
        core::ptr::without_provenance_mut(self.ip)
    }
    pub fn sp(&self) -> *mut c_void {
        core::ptr::without_provenance_mut(self.sp)
    }
    pub fn symbol_address(&self) -> *mut c_void {
        core::ptr::without_provenance_mut(self.start)
    }
    pub fn module_base_address(&self) -> Option<*mut c_void> {
        None
    }
}

pub unsafe fn trace(cb: &mut dyn FnMut(&super::Frame) -> bool) {
    unsafe extern "C" {
        fn edos_trace(frames: *mut Frame, cap: usize) -> usize;
    }
    let mut frames = [Frame::default(); 128];
    let n = unsafe { edos_trace(frames.as_mut_ptr(), frames.len()) };
    for &inner in &frames[..n] {
        if !cb(&super::Frame { inner }) {
            break;
        }
    }
}
