# SPDX-License-Identifier: MIT
cmake_minimum_required(VERSION 3.22)
project(rust_guest C)
find_package(efi64dos CONFIG REQUIRED)
efi64dos_add_driver(rustlink serial.c)
set(doc "${EFI64DOS_SDK_ROOT}/share/doc/efi64dos/rust")
file(READ "${doc}/LICENSE-MIT" license)
file(READ "${doc}/COPYRIGHT" copyright)
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/RUST-LICENSE.txt" "${copyright}\n${license}")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/RUST-LICENSE.txt" DESTINATION usr/share)
file(GLOB runtime CONFIGURE_DEPENDS "${EFI64DOS_SDK_ROOT}/lib/rustlib/x86_64-unknown-efi64dos/lib/*.rlib"
    "${EFI64DOS_SDK_ROOT}/lib/rustlib/x86_64-unknown-efi64dos/*.obj")
foreach(tool cargo rustc)
    add_custom_command(OUTPUT "${tool}.exe"
        COMMAND "${EFI64DOS_SDK_ROOT}/bin/edos-rustc" --edition=2024 -O --cfg "${tool}_client"
                "${CMAKE_CURRENT_SOURCE_DIR}/client.rs" -o "${CMAKE_CURRENT_BINARY_DIR}/${tool}.exe"
        DEPENDS client.rs ${runtime} "${EFI64DOS_SDK_ROOT}/bin/efi64dos-rust-link" "${EFI64DOS_SDK_ROOT}/bin/edos-rustc" VERBATIM)
    add_custom_target("${tool}-client" ALL DEPENDS "${tool}.exe")
    install(PROGRAMS "${CMAKE_CURRENT_BINARY_DIR}/${tool}.exe" DESTINATION bin)
endforeach()
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/rustlink.kd" DESTINATION usr/lib)
