#!/bin/sh
# SPDX-License-Identifier: MIT
set -e
rustc -vV
cargo --version
cargo new guestdemo
cd guestdemo
echo 'fn main() { println!("guest sum = {}", (1..=6).sum::<i32>() * 2); }' > src/main.rs
cargo check
cargo run
rustc src/main.rs -o direct.exe
./direct.exe
