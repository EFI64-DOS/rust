#!/bin/sh
# SPDX-License-Identifier: MIT
# Use a new writable directory on an EFS developer disk with network access.
set -e
cargo -vV
cargo new sample
cd sample
echo 'itoa = "1"' >> Cargo.toml
echo 'fn main() { println!("crate result = {}", itoa::Buffer::new().format(42)); }' > src/main.rs
cargo run
# Discard artifacts to require a rebuild using only the local registry cache.
cargo clean
cargo run --locked --offline
