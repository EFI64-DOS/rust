// SPDX-License-Identifier: MIT
use crate::{fs::File, io::*, sys::AsInner};

pub trait Descriptor {
    fn number(&self) -> i32;
}
impl Descriptor for File {
    fn number(&self) -> i32 {
        self.as_inner().0
    }
}
macro_rules! console {
    ($t:ty,$fd:literal) => {
        impl Descriptor for $t {
            fn number(&self) -> i32 {
                $fd
            }
        }
    };
}
console!(Stdin, 0);
console!(StdinLock<'_>, 0);
console!(Stdout, 1);
console!(StdoutLock<'_>, 1);
console!(Stderr, 2);
console!(StderrLock<'_>, 2);

pub fn is_terminal(t: &impl Descriptor) -> bool {
    unsafe extern "C" {
        fn isatty(fd: i32) -> i32;
    }
    unsafe { isatty(t.number()) == 1 }
}
