# SPDX-License-Identifier: MIT
set(rust_target x86_64-unknown-efi64dos)
set(rust_dir lib/rustlib/${rust_target})
set(RUST_BACKTRACE_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/upstream/library/backtrace" CACHE PATH
    "Optional local backtrace-rs Git checkout")
file(GLOB platform CONFIGURE_DEPENDS src/*.rs)
add_custom_command(OUTPUT sysroot.stamp
    COMMAND "${CMAKE_COMMAND}" -E env "EDOS_OFFLINE=${CONFIG_OFFLINE}" python3 -B "${CMAKE_CURRENT_SOURCE_DIR}/build.py" "${CMAKE_CURRENT_BINARY_DIR}"
            --backtrace "${RUST_BACKTRACE_SOURCE}"
    COMMAND "${CMAKE_COMMAND}" -E touch sysroot.stamp
    DEPENDS build.py overlay.py toolchain.py ${platform} ${rust_target}.json
    VERBATIM)
foreach(part glue syscalls)
    if(part STREQUAL "glue")
        set(source "${CMAKE_CURRENT_SOURCE_DIR}/src/glue.c")
    else()
        set(source "${EFI64DOS_WORKSPACE}/musl-libc/runtime/syscalls.c")
    endif()
    add_custom_command(OUTPUT ${part}.obj
        COMMAND "${CMAKE_C_COMPILER}" ${COMMON_CFLAGS} -O2 -U_WIN32 -U_WIN64 -nostdlibinc
                "-I${CMAKE_BINARY_DIR}/musl-libc/edos/include"
                -c "${source}" -o ${part}.obj
        DEPENDS "${source}" efi64dos_musl VERBATIM)
endforeach()
add_custom_target(rust-sdk ALL DEPENDS sysroot.stamp glue.obj syscalls.obj)
configure_file(upgrade.cmake.in upgrade.cmake @ONLY)
install(SCRIPT "${CMAKE_CURRENT_BINARY_DIR}/upgrade.cmake")
install(FILES examples/native-std.rs DESTINATION share/doc/efi64dos/rust/examples)
install(DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/lib/" DESTINATION "${rust_dir}/lib")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/glue.obj" "${CMAKE_CURRENT_BINARY_DIR}/syscalls.obj"
    ${rust_target}.json toolchain.py DESTINATION "${rust_dir}")
install(PROGRAMS edos-clang edos-rustc cargo-efi64dos efi64dos-rust-link DESTINATION bin)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/LICENSE-MIT" "${CMAKE_CURRENT_BINARY_DIR}/LICENSE-APACHE"
    "${CMAKE_CURRENT_BINARY_DIR}/COPYRIGHT" README.md DESTINATION share/doc/efi64dos/rust)
install(DIRECTORY examples/hello DESTINATION share/doc/efi64dos/rust/examples
    PATTERN "target" EXCLUDE)

# Optional source export for native compiler port work. Never built by default.
add_custom_target(rust-compiler-sources
    COMMAND python3 -B "${CMAKE_CURRENT_SOURCE_DIR}/prepare_compiler.py"
            "${CMAKE_CURRENT_BINARY_DIR}/compiler-sources"
    DEPENDS prepare_compiler.py toolchain.py
    VERBATIM)
