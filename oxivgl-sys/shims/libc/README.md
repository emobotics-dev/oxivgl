# The C library LVGL is compiled against on ESP targets

No C library ships with the firmware: every function LVGL calls is provided by the Rust side —
`malloc`/`realloc`/`free` by esp-alloc, `mem*` and the libm functions by `compiler_builtins`,
the `str*` functions by this crate (`src/string_impl.rs`). These headers declare exactly those,
so LVGL compiles with esp-clang and its freestanding headers alone (`-nostdlibinc`), with no
GCC sysroot. A declaration here without a definition on the Rust side fails at link time.
