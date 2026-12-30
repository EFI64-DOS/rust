// SPDX-License-Identifier: MIT
use crate::alloc::Layout;
unsafe extern "C" {
    fn malloc(n: usize) -> *mut u8;
    fn free(ptr: *mut u8);
}
pub unsafe fn alloc(layout: Layout) -> *mut u8 {
    // Save the original allocation immediately before the aligned address.
    let align = layout.align().max(size_of::<usize>());
    let Some(size) = layout
        .size()
        .checked_add(align)
        .filter(|&n| n <= isize::MAX as usize)
    else {
        return crate::ptr::null_mut();
    };
    unsafe {
        let base = malloc(size);
        if base.is_null() {
            return base;
        }
        let result = base.add(align - base.addr() % align);
        result.cast::<*mut u8>().sub(1).write(base);
        result
    }
}
pub unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    let ptr = unsafe { alloc(layout) };
    if !ptr.is_null() {
        unsafe { ptr.write_bytes(0, layout.size()) };
    }
    ptr
}
pub unsafe fn dealloc(ptr: *mut u8, _: Layout) {
    unsafe { free(ptr.cast::<*mut u8>().sub(1).read()) };
}
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    unsafe { super::realloc_fallback(ptr, layout, size) }
}
