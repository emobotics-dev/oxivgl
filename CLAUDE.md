# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## MANDATORY: Consult Specs Before Any Change

**Before designing, implementing, or reviewing ANY code change**, read and follow the relevant specifications in `docs/`. This is not optional — every design decision, API addition, wrapper method, example, and test MUST comply with these specs. Check compliance DURING implementation, not after.

| Spec | When to consult |
|------|----------------|
| `spec-api-vision.md` | Any public API change — naming, return types, safety model |
| `spec-memory-lifetime.md` | Any code touching pointers, lifetimes, Drop, styles, animations |
| `spec-widget-wrapper.md` | Any new widget/module — struct pattern, SAFETY comments, doc comments, tests |
| `spec-example-porting.md` | Any new/modified example — run_host.sh, README, screenshots, doc audit |

## Build & Test

Toolchain: `esp` for host and every target (set via `rust-toolchain.toml`), the one
CI builds with. No GCC: esp-clang compiles LVGL's C for all three boards, the Xtensa
boards link with `ld.lld`.

`LIBCLANG_PATH` names esp-clang (the CI image and the devcontainer set it), which
`oxivgl-sys/build.rs` compiles with; host builds point it at the native libclang
through `llvm-config`, as `run_tests.sh` does.

```sh
# Check host (std, no ESP toolchain needed):
cargo check

# Check the library for a chip (requires Xtensa toolchain). src/ is generic
# over DisplayOutput, so the chip feature is all it needs:
cargo +esp -Zbuild-std=alloc,core check --target xtensa-esp32-none-elf --features esp-hal,esp32,log-04
cargo +esp -Zbuild-std=alloc,core check --target xtensa-esp32s3-none-elf --features esp-hal,esp32s3,log-04

# Build an example for a board (via the m5stack-core BSP). The fire27/cores3
# feature selects the chip across the esp-hal family, the BSP board, and
# oxivgl's chip feature (see examples/common):
cargo +esp -Zbuild-std=alloc,core build --target xtensa-esp32-none-elf   --release --features fire27 --example getting_started1
cargo +esp -Zbuild-std=alloc,core build --target xtensa-esp32s3-none-elf --release --features cores3  --example getting_started1

# Run tests (preferred — handles SDL_VIDEODRIVER, test separation):
./run_tests.sh unit        # unit + doc tests
./run_tests.sh int         # integration tests (needs SDL_VIDEODRIVER=dummy)
./run_tests.sh pool        # LVGL runtime memory pool registration
./run_tests.sh leak        # memory leak detection tests
./run_tests.sh all         # all of the above

# Run single unit test directly:
cargo test to_lvgl_half

# Audit doc coverage (should report 0 missing):
./run_docs.sh --check   # fails on undocumented items AND on doc-build errors

# Do NOT audit with `cargo doc ... | grep "warning:"` — broken intra-doc links
# are `error:`, and a failed doc build produces no HTML at all, so that pipeline
# reports a clean audit while the module is silently absent from the docs.

# Run host example (interactive SDL window):
./run_host.sh getting_started1

# Capture screenshot (headless, no window):
./run_host.sh -s getting_started1

# Capture all screenshots:
./run_host.sh -s

# Flash an example (requires Xtensa toolchain + connected board):
./run_fire27.sh getting_started1   # M5Stack Fire27 (ESP32)
./run_cores3.sh getting_started1   # M5Stack CoreS3 (ESP32-S3)

# Run LVGL's benchmark demo — the broadest render-pipeline diagnostic available
# (see docs/render-pipeline.md). Uses examples/conf-benchmark, a second lv_conf.h
# with LV_USE_DEMO_BENCHMARK on, selected via DEP_LV_CONFIG_PATH. ~900 KB of
# flash; never in a production image.
./run_benchmark.sh host            # SDL window
./run_benchmark.sh fire27          # flash + monitor
```

## CI & Hosting

- **Hosted on Forgejo** (`http://forgejo:3000/emobotics/oxivgl`) — `fj`/`fj-ex`
  for PRs, issues and Actions, not `gh`. The GitHub repo
  (`emobotics-dev/oxivgl`) is now a **read-only mirror**, updated before each
  crates.io release. Public-facing metadata (`repository`/`homepage`, the README
  install snippet, and the `m5stack-core`/`esp-hal` git-dep forks) deliberately
  points at the mirror, because Forgejo is LAN-only and external consumers must
  be able to resolve it.
- **CI** lives in `.forgejo/workflows/ci.yml`, on the self-hosted `rust`/`esp32`
  runners. Host legs (unit/doc/integration/pool/leak/doc-audit/screenshots) plus
  a firmware leg per board, behind a single `ci-passed` aggregate gate.
- **CI image**: everything runs in `registry:3000/emobotics/ci-images/esp-ci:vN`, the
  image of every emobotics ESP repo (built in `emobotics/ci-images`), with everything
  baked at **image-build time** — no job installs anything at runtime
  (`conventions/containers.md §1`). The devcontainer copies from `esp-dev:vN`, the same
  version, which ci.yml checks; tags are immutable, a new image is a new `N`.

## Architecture

`no_std` (embedded) / `std` (host) library providing LVGL bindings for ESP32 UIs.

**Entry point**: `view::run_app::<V: View>(w, h, bufs, view)` and its nav/keypad/encoder
siblings are async combined refresh+event loops, for pipelines whose flush wait doesn't
block. For a blocking `FlushSync` or scan-out, split the work: `Ui::init`, then the async
`Ui::run_events`/`run_events_nav` event loop alongside the blocking `Ui::refresh()` step
(the only place `lv_timer_handler` runs), driven from the render thread's executor idle
hook (`Callbacks::on_idle`).

**Layering** (top to bottom):
1. `view` — `View` trait (`create`/`update`) + render loop
2. `widgets` — type-safe LVGL widget wrappers (`Arc`, `Bar`, `Label`, `Scale`, `Led`, …)
3. `display` — `DisplayOutput` trait, DMA `LvglBuffers`, flush pipeline (`DRAW_OPERATION`/`FLUSH_OPERATION` channels)
4. `driver` — `LvglDriver::init()`, tick source, log bridge
5. `oxivgl-sys` — raw C bindings (workspace sys crate, downloads LVGL at build time)

**Flush pipeline** (ESP32 only, `feature = "esp-hal"`):
- LVGL calls `flush_callback` (ISR-safe) → sends `DrawOperation` to `DRAW_OPERATION` channel
- `flush_frame_buffer` task receives it → calls `DisplayOutput::show_raw_data` → signals `FLUSH_OPERATION`
- `wait_callback` (on LVGL task) blocks in the registered `FlushSync`, then calls `lv_display_flush_ready`.
  The primitive is injected, not chosen: `WaitiFlushSync` (default) parks the core with `waiti 0` for the
  whole transfer; `SemaphoreFlushSync` (`rtos-sem`) yields to the scheduler instead. See `docs/render-pipeline.md`.

**Host target**: `LvglDriver::init` calls `init_host_display` (SDL2 backend via `oxivgl-sys`). Unit tests run on host without display hardware.

## Build System

- **Defaults should just work.** `cargo check`, `cargo test`, and `cargo doc` should work without explicit env vars, toolchain overrides, or target flags. Host-specific config (`LIBCLANG_PATH`, nightly toolchain) is handled by `.cargo/config.toml` and `rust-toolchain.toml`. ESP32-specific config (ESP clang path) is auto-detected in `oxivgl-sys/build.rs`. When adding build infrastructure, prefer declarative config over manual flags.
- **All targets**: `oxivgl-sys/build.rs` (cc crate) downloads LVGL v9.5.0 and compiles it from source. For Xtensa, `source ~/.clco-env` puts the ESP toolchain in PATH.
- `lv_conf.h` is **owned by the application**, not the library. The examples ship their config in `examples/conf/lv_conf.h`; `examples/conf-benchmark/` is a second one that additionally enables LVGL's benchmark demo (see its README). Every `.c` file next to an `lv_conf.h` is compiled too — that is how sources outside `lvgl/src`, such as the demos, enter the build without a second LVGL compilation. Applications using oxivgl as a dependency must supply their own `lv_conf.h` and set `DEP_LV_CONFIG_PATH` to a directory containing it. The workspace default (`examples/conf`) is set in `.cargo/config.toml` and is only authoritative for the examples and tests in this repo.
- **Changes to LVGL itself are patches, not code**: `oxivgl-sys/patches/` holds a quilt-style numbered series applied to the extracted tree by `build.rs`, in filename order. **One patch is one change**, which may touch several files; each file-diff names its target in its own `+++ b/` header, and a new file is created the normal way, with a diff against `/dev/null`. Patches carry the reasoning of the commit they came from as a header, which the applier ignores. To change one, edit the patch — never the extracted tree, which is regenerated whenever the series changes. A hunk that stops applying is a hard build error by design: re-cut it against the new LVGL rather than making it tolerant. Applying a patch only proves the hunks still match, so build after re-cutting; an include path can apply cleanly and still fail to compile.
- **A patch is a build input, not only a source transformation.** Editing one changes the compiled artifact even when the tree it produces is byte-identical — a patch edit and a pure regrouping have both been observed to change the firmware image with no difference in the generated source (likely the build-script fingerprint reaching `OUT_DIR`, unconfirmed). So a previously measured image is invalidated by any change to the series, and two commits must never be assumed to produce the same binary. Keep the two questions apart: *same artifact* is hash equality, and *same behaviour* is that no compiled input differs — only the second licenses carrying a hardware measurement forward, and the hash answers it in neither direction. To transfer a measurement across a documentation-only commit, check that the produced LVGL tree is byte-identical and that `src/`, `oxivgl-sys/patches/`, `oxivgl-sys/build.rs` and the crate versions are untouched. `build.rs` belongs in that set despite being build-time only: it decides which patches apply and how they are split, so it can change the produced tree with no patch file changing.
- **CRITICAL — single LVGL source**: LVGL must only be compiled once, by `oxivgl-sys`. Never add a second compilation (e.g. cmake) from a different LVGL source tree — struct layouts change between versions, causing silent memory corruption on ESP32 (see issue #55).

## Specifications

- **API vision**: `docs/spec-api-vision.md` — design principles.
- **Memory & lifetime safety**: `docs/spec-memory-lifetime.md` — governs all core library changes.
- **Widget wrappers**: `docs/spec-widget-wrapper.md` — how to wrap a new LVGL widget.
- **Example porting**: `docs/spec-example-porting.md` — how to translate LVGL C examples.

## Hard Rules for Examples

Examples are the public face of the library. Every example file (`examples/*.rs`)
MUST satisfy these invariants — **no exceptions**:

- **Zero `unsafe`** — not a single `unsafe` block or `unsafe fn`
- **Zero `use lvgl_rust_sys` / `use oxivgl_sys`** — no direct FFI imports
- **Zero working around missing wrappers** — if a wrapper is needed, add it to `src/`

If an LVGL concept cannot be demonstrated without violating these rules, **simplify
the example** (note what was simplified) or **defer it** (list as blocked in the
coverage table). See `spec-example-porting.md` §2 and §6.

CI enforces this with `grep` — a PR that introduces `unsafe` or `use lvgl_rust_sys` in
any example file will fail.

## Key Constraints

- LVGL must run on a **single task** — no concurrent calls from other tasks/interrupts.
- `LvglBuffers` must be `'static` (allocated as `static mut` by the caller).
- Physical values → LVGL integer range: `widgets::to_lvgl(v, max)` maps to `0..LVGL_SCALE` (1000).
- Logging: use `defmt` feature for embedded, `log-04` for host/demo.
- **`unsafe extern "C" fn` (Rust 2024)**: unsafe calls inside must use explicit `unsafe {}` blocks.
- **`lv_anim_enable_t`** is `bool` in bindings — use `false`/`true` (no named constant).
- **`Align` enum** covers all `lv_align_t` values 0–21 including `Out*` variants; prefer it over raw constants.
