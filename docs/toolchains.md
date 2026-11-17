# C toolchains: LLVM and GCC

oxivgl compiles LVGL's C for the ESP targets with one of two toolchains, and the build is told
which, never left to guess:

| `ESP_TOOLCHAIN` | C compiler | Xtensa linker | image (ci-images) | used for |
|---|---|---|---|---|
| `llvm` | esp-clang | ld.lld (esp-llvm) | `esp-ci`, `esp-dev` | every routine build |
| `gcc` | Espressif GCC (`esp-16.1.0_20260609`) | GNU ld, through the chip's GCC driver | `esp-ci-gcc` | comparisons, on demand (`.forgejo/workflows/gcc.yml`) |

The image sets `ESP_TOOLCHAIN` and the Xtensa linker (`CARGO_TARGET_<TRIPLE>_LINKER`); this repo
names neither. `oxivgl-sys`'s build script panics on an ESP target when `ESP_TOOLCHAIN` is unset
or anything but `llvm`/`gcc`. One build, one toolchain: an image carries only its own, so
a build cannot mix them, and the image a measurement was built in says what it measured. RISC-V
(ESP32-S31) links with rustc's own rust-lld in both images.

Both compilers see the same C library: none. LVGL is built against `oxivgl-sys/shims/libc`, the
declarations of exactly what the Rust side defines (`malloc`/`realloc`/`free` from esp-alloc,
the `str*` functions from `oxivgl-sys/src/string_impl.rs`, `mem*` and the libm functions from
the ROM and `compiler_builtins`), plus each compiler's own freestanding headers. bindgen parses
with esp-clang's libclang under both: it reads headers, it compiles nothing.

## What differs between them, and why it matters

### Small struct returns (ABI)

esp-clang returns a struct or union of at most 4 bytes through a hidden pointer (`sret`); rustc
and GCC return it in registers. Clang's Xtensa ABI does this for every aggregate return
(`DefaultABIInfo` in `clang/lib/CodeGen/Targets/Xtensa.cpp`). A binding that declares the
register return links and then reads garbage, silently: `lv_color_hex` and 57 other functions
(colours, style values, HSV) return such a struct. Under `llvm`, the build script detects the
convention with an IR probe and rewrites those bindings to the sret form; under `gcc` the
bindings are already right and nothing is rewritten.

### Calls: long, and whether the linker shortens them

An Xtensa `call8` reaches ±512 KiB; a CoreS3 image's code is over 1.1 MB. Both compilers
therefore emit long calls (`l32r aN, <literal>` + `callx8 aN`), and the difference is what
happens next:

- GCC (`-mlongcalls`) marks each long call with `R_XTENSA_ASM_EXPAND`. GNU ld turns a marked
  call whose target is in range into a direct `call8`, and merges identical literals.
- esp-clang emits every call long and unmarked (its `isLongCall` is unconditional;
  `-mlongcalls` is ignored with a warning, `-mlong-calls` is rejected), and LLVM's Xtensa
  constant pool never shares an entry between two uses. ld.lld does no Xtensa relaxation and no
  literal merging.

So clang-built C keeps a literal load per call site, where GCC + GNU ld would call directly.
On the CoreS3 that was 5 351 `call8` in GCC-built LVGL against none in clang-built LVGL.

## Measured (CoreS3 EVCC, two-board rig, 10 sessions per arm)

Instrumented with the firmware's `lat-probe` feature: instruction-cache counters, APP-core
compute per session, render time per second and per rendered frame. Results that stand
(each compares one source with itself):

- **`-O3` for LVGL buys nothing.** Render time per frame stays the same within each compiler,
  APP-core time changes by −3 % to +1.5 %, and LVGL's code grows 18 % (clang) and 46 % (GCC).
  `-Os` stays the default; per-file `-O3` only for hot files a profile names.
- **GNU ld beats ld.lld on the same GCC objects:** render time per frame −17 % (36.4 → 30.2 ms),
  APP-core time −4 %, `.text` −112 KB. That is the relaxation and literal merging above.
- **Rendering competes with the other core through the shared instruction cache.** Blanking the
  panel cut the APP core's crypto time by about 20 %, under either toolchain.

**esp-clang + ld.lld against GCC + GNU ld, on one source** (oxicharge `966d7c32`, this crate at
`9956fca`; each arm built in its own image in one CI run; CoreS3 EVCC with the firmware's
`lat-probe`, Korvo-1 SECC as peer, 10 sessions per arm, 2026-11-15). Controls held: every board
reported its intended image, and every arm flushed 6.37 KiB per flush. Render time is compared
per 5 s window, window against window, because each window shows a different screen:

| | GCC against LLVM, `-Os` | GCC against LLVM, `-O3` |
|---|---|---|
| render time per frame (median of window ratios) | −3 % (IQR −11 … +8 %) | −16 % (IQR −29 … −5 %) |
| render time over the run | −1.2 % | −7 % |
| APP-core compute per session | −4 % (7 of 9 sessions faster) | ±0 |
| CoreS3 `.text` | −148 KB (1 117 366 B against 1 265 587 B) | −102 KB |
| icache misses per second | −5 % | −3 % |

At `-Os`, the shipping setting, the render difference is inside the window-to-window noise;
GCC's code is 12 % smaller and its APP-core time 4 % lower. The earlier, confounded comparison's
GCC arms (oxivgl 0.9.2) flushed in 13.2 KiB pieces; here every arm flushes 6.4 KiB at the same
KiB/s, so the flush size follows the oxivgl version, not the compiler.

**Decision: `llvm` is the default**, and `gcc` stays for comparisons only. At the shipping `-Os`
GCC's advantage is 12 % of code and 4 % of APP-core time, with rendering inside the noise; one
toolchain for Rust and C is worth more than that.

**The render regression since 0.9.2 was LVGL patch 0008, not the toolchain.** 0.9.2 rendered the
same screens in about two thirds of the time of `9956fca`, flushing 13.2 KiB pieces against 6.4 KiB.
0008 made a label's dirty area exactly its box, so the lines of a terminal stopped overlapping, and
LVGL joins only areas that overlap: each line became its own area, and each area repeats the tree
walk, the draw tasks under it and a flush. Patch 0010 joins areas when their union costs less than
`LV_REFR_AREA_OVERHEAD_PX` more than both; on the CoreS3 that brings 0.9.2's frame times back
with 0008 in place (CHANGELOG, patch 0010).

## How to measure one toolchain against the other

1. One source: the arms differ in the toolchain and nothing else. Diff anything swapped in.
2. Each arm built in its own image (`esp-ci` / `esp-ci-gcc`), never one with both.
3. Controls first: the image identity of every board, and a metric that must not differ
   (flushes per frame); read the rest only if they match.
4. At least 10 sessions per arm on the same rig, the same peer image for all arms.
