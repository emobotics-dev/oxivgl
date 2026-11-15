# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **`ESP_TOOLCHAIN` selects LVGL's C toolchain on ESP targets, and is required.**
  `llvm`: esp-clang, as before; `gcc`: Espressif's GCC, the same sources and
  `shims/libc` headers, no sret rewrite (GCC returns small structs in registers,
  as rustc does). The build panics without it: ci-images' `esp-ci`/`esp-dev` set
  `llvm`, `esp-ci-gcc` sets `gcc`, and the image also names the Xtensa linker,
  so `.cargo/config.toml` no longer does. **Breaking** for builds outside those
  images: export `ESP_TOOLCHAIN` and the linker. What differs between the two
  toolchains and what was measured: `docs/toolchains.md`. GCC builds on demand
  (`.forgejo/workflows/gcc.yml`).
- **`view::run_app_nav_encoder_fixed(…, period_ms)`: a fixed frame rate.**
  Each beat polls the views and draws at once, on an absolute grid, so every
  frame shows the newest values and the rate does not sag with load. A frame
  that overruns its beat costs one late frame, never a queue of them. The
  default loops schedule the next poll at `now + period` after the draw, so the
  real period was the target plus the draw time: a 100 ms setting drew every
  ~140-170 ms, a 30 ms one every ~45-58 ms, measured on an ESP32 meter page.
  With the fixed beat it holds 100-102 ms. LVGL's refresh timer keeps the beat's
  period, so `lv_sysmon` FPS stays right, and runs only on the beat.

### Changed

- **LVGL patch 0010: dirty areas join when one redraw costs less than two.**
  `LV_REFR_AREA_OVERHEAD_PX` (default 0, upstream's rule) prices an area's fixed
  cost in pixels: the tree walk, the draw tasks under it and a flush. LVGL
  joined only overlapping areas, so stripes that touch, such as a column of
  labels, were redrawn one area each. Patch 0008 made label areas exact, which
  stopped them overlapping and split a terminal's lines into one area each:
  on a CoreS3, 6.4 KiB flushes instead of 13.2 KiB and frames 30 % longer.
  At 5800 px there, frames take 36 ms against 51 ms with 0008 alone and 39 ms
  without it, so 0008 keeps its smaller areas and loses its cost (10 sessions
  per window, interleaved). `examples/conf` sets it, so the tests join.
- **LVGL patch 0008: a label's extra draw area is its font's real overhang.**
  LVGL reserved `line_height / 4` on every side for glyphs reaching out of the
  box, and repainted that margin on every text change: a 28 px value redrew
  110 x 42 px for a 96 x 28 px box. Built-in fonts are now scanned once per
  style refresh; an upright face reserves what its glyphs use, usually nothing.
- **LVGL patch 0009: the software arc skips an area in its ring's hole or
  beyond its circle.** Three masks per pixel were built for any dirty area that
  met the arc's bounding box, so a number printed inside a gauge paid for the
  arc twice (track and indicator) on every change. On an ESP32 meter page,
  0008 + 0009 cut repainted pixels 39 % and render load 25 %.
- **LVGL patch 0007: `lv_draw_line` creates no task for a line outside the
  clip area.** Every line used to be built, evaluated and dispatched as a draw
  task, then clipped to nothing by the renderer. A widget that draws many lines
  pays that per line in every dirty area: an `lv_scale` with 16 ticks under a
  gliding label cost ~30 line tasks per frame. On an ESP32 meter page that
  redraws every frame, frame time 29.7 -> 25.5 ms (-14 %). A line with a drop
  shadow is still drawn, since the shadow may reach in.

### Fixed

- **The navigator loops no longer carry the root view in their futures.**
  `run_app_nav*` and `Ui::run_nav`/`run_events_nav*` took `initial` by value
  as `async fn` parameters, so the view sat in the future of every async layer
  until the loop boxed it: three copies for `run_app_nav_encoder_fixed`. On
  ESP32 a task's future lives in `.bss`, and fire27's `.bss` is its main stack,
  so a 2 KB root view cost 6 KB of it. They now box the view when called and
  return `impl Future<Output = Never>` (`view::Never` is `!`), so the future
  holds a pointer. Callers that `.await` or `join` them are unaffected.

- **An encoder burst no longer loses turns or reorders them against clicks.**
  Turns and clicks were separate counters, and a read that reported a click
  PRESSED carried every pending turn, which LVGL discards on a pressed read:
  `turn(1); turn(1); click()` before one read clicked the OLD focus, and
  `click(); turn(1)` lost its order. `EncoderState` now queues events in
  arrival order (consecutive turns merge) and the read callback delivers one
  per read, draining a burst within one `lv_indev_read`. A full queue is
  counted and logged. Found by reading the read callback; reproduced by two
  host tests, no device failure traced to it yet.

- **`oxivgl::demo` did not compile on any allocator but LVGL's own.** 0.9.1
  added `layer_chunk_available` between `free_heap`'s `#[cfg(lvgl_builtin_malloc)]`
  and the function it gated, so the attribute moved to the new helper. With
  `LV_USE_STDLIB_MALLOC` set to anything but `LV_STDLIB_BUILTIN`, `free_heap`
  was then defined twice and `layer_chunk_available` not at all: an application
  on the C library's allocator that enabled `LV_USE_DEMO_BENCHMARK` (korvo1-bsp's
  examples) failed with E0428/E0425 inside this crate. The helper now sits above
  `free_heap`'s docs and exists under every allocator, as its own doc says it
  should, and CI builds the demo a second time on the benchmark configuration
  with `LV_USE_STDLIB_MALLOC` rewritten to `LV_STDLIB_CLIB` — the existing leg
  only ever compiled the builtin side of that cfg.

## [0.9.2] — 2026-09-12

### Fixed

- **A lent LVGL pool could not be taken back.** A consumer that lends LVGL a
  pool for the duration of an operation — `lv_mem_add_pool` before,
  `lv_mem_remove_pool` after — could find it permanently held. Every label
  marked for a text refresh registers a callback on the display and removes it
  on the next layout pass, so a display's event list churns continuously while
  anything is drawing; the pointer array reallocates and TLSF is free to place
  the new buffer in the lent pool. Removal requires the pool empty, and the
  block cannot be trimmed away because `block_can_split` needs `16 + size`
  while `block_size_min` is 12, so a 12-byte block pins a 32 KiB window. The
  per-callback descriptors had the same problem, living on LVGL's heap for as
  long as the callback is registered.

  Event-list memory — both the array and the descriptors — now comes from an
  allocator that is not LVGL's, so it cannot enter a lent pool at all. This is
  unconditional: a conditional route would leave the default build carrying the
  defect with nothing to observe it.

  **Visible effect:** `lv_mem_monitor` totals drop by roughly 1.4 KB on a
  running UI, and event-list memory now counts against the Rust heap instead.
  Applications that budget the two heaps separately should re-check both.

- **The host test and doc scripts inherited the ESP bindgen environment.**
  `run_tests.sh`, `run_host.sh` and `run_docs.sh` took whatever
  `LIBCLANG_PATH` and `BINDGEN_EXTRA_CLANG_ARGS` a devcontainer pre-exports for
  cross builds, so in a container set up to build for ESP the host suite could
  not run at all — bindgen read the host headers through a 32-bit target and
  died on `'bits/libc-header-start.h'`. `run_docs.sh` had a guard for this and
  it was inert: `${LIBCLANG_PATH:-/usr/lib64}` substitutes only when the
  variable is *unset*, never when it is set wrong, which is the only case it
  existed for.

- **bindgen was never told the target on host builds.** `-target` was passed
  only when cross-compiling, so a host build parsed with whatever the loaded
  libclang defaults to. With an esp-clang `LIBCLANG_PATH` that default is
  Xtensa and the build aborts on pointer width (`left: 4, right: 8`). The two
  script fixes and this one address independent faults: a container with only
  one of them still fails, differently.

### Changed

- **LVGL modifications are unified diffs, not string replacement in
  `build.rs`.** `oxivgl-sys/patches/` holds a quilt-style numbered series
  applied in filename order, one patch per change rather than per file, each
  carrying the reasoning of the commit it came from. The previous helpers
  searched for
  literal source fragments and returned *quietly* when an anchor was missing,
  so an LVGL bump would have silently stopped applying them — a green build
  with the fixes gone. A hunk that no longer applies is now a hard build error
  naming the patch and the file. No behaviour change: the tree the new
  mechanism produces is byte-identical to the one the old code produced.

### Added

- **`oxivgl::demo::benchmark` — LVGL's benchmark demo as a safe call (#11).**
  `lv_demo_benchmark` is the broadest end-to-end diagnostic LVGL ships (~30
  scenes covering rectangles, borders, shadows, images, text, arcs, masking,
  blending and scrolling), but it cannot be called directly from an oxivgl
  application: it builds every scene on the *active* screen and starts each one
  with `lv_obj_clean(lv_screen_active())` (`lv_demo_benchmark.c:638`). That
  deletes every widget the running `View` holds a pointer to — a use-after-free
  on the next `View::update` and a double free when the `View` drops. Saving and
  restoring `lv_screen_active()` does not help; the pointers are already
  dangling. `benchmark()` runs the demo on a throwaway screen instead, restores
  the application's screen when the run ends, and deletes the throwaway together
  with the header label the demo leaves behind on the top layer (which also owns
  the sysmon observer). Results arrive as an owned `Summary` — per-scene and
  overall FPS, CPU, render time and flush time, already divided by their sample
  counts the way LVGL's own summary table divides them.

  Preconditions are enforced rather than left to produce plausible-looking
  numbers. `LV_USE_PERF_MONITOR` must be on -- the demo samples the sysmon
  performance subject, and without it every scene records nothing and the run
  reports `0 FPS over 0 scenes`. The heap must actually hold the 128 KB LVGL's
  own guards ask for, checked against `lv_mem_monitor` at the call rather than
  against a compile-time constant, so a configuration that reserves the space
  but never registers the pool is refused with both figures instead of failing
  mid-run. Repeat runs are supported: LVGL's per-scene accumulators are
  file-static and `lv_demo_benchmark()` resets only `scene_act`, so they are
  zeroed at the start of each run -- without that a second run divides blended
  samples by a doubled count and reads plausibly wrong. Overlapping runs are
  still refused.

  Enabling the demo is the application's decision, taken in its `lv_conf.h`
  (`LV_USE_DEMO_BENCHMARK 1`, which also requires `LV_USE_DEMO_WIDGETS 1` for
  the final scene) — not a cargo feature, which could not work because the demo
  sources are wrapped in that `#if`. `oxivgl-sys` compiles LVGL's `demos/` tree
  whenever `lv_conf.h` sets `LV_BUILD_DEMOS 1`, so an application needs no
  `#include` shims of its own; `examples/conf-benchmark` is a ready-made
  configuration directory, and `./run_benchmark.sh` selects it. `oxivgl::demo`
  exists only when those symbols do: `oxivgl-sys` reports the demo's presence in
  the generated bindings as `cargo:demo_benchmark`, which becomes the
  `demo_benchmark` cfg. **The demo costs roughly 900 KB of flash, nearly all of
  it image assets — it must never be in a production image.**

### Changed

- **Upgrading from 0.8.x needs carets, and both crates patched.** `oxivgl-sys`
  declares `links = "lv"`, so an exact pin (`=0.8.0`) cannot take 0.9.1 by
  `[patch]`: the requirement is unsatisfiable, the registry copy is kept
  alongside, and the failure is a `links` collision or split
  `oxivgl_render_scratch_*` symbols, naming neither version. Requirements take
  carets — `oxivgl-sys` need only be declared by consumers that call it
  directly — but `[patch.crates-io]` must list **both** crates at the **same
  rev**, since the hooks are emitted by the sys crate with their Rust half in
  `oxivgl`.

- **Moved to the esp-hal 1.2 stack.** `esp-hal` `1.2` (the optional library dep
  and the xtensa example harness), `esp-radio-rtos-driver` 0.4, `esp-rtos` 0.4,
  `esp-sync` 0.3, `esp-bootloader-esp-idf` 0.6, and the fork patch moves to
  `local-1.2` — our SPI/DMA fixes rebased onto upstream **1.2.1**.

  The **library** needed no source change — its whole esp-hal surface is the
  `#[esp_hal::ram]` attribute, which 1.2 keeps. Nothing here names a
  pre-release, so a consumer's plain `^1.2` unifies with it.

  Requirement and patch move together, and the requirement must stay a plain
  caret. One that does *not* name a pre-release cannot accept a fork at
  `-rc.0`, and cargo drops an unmatched patch **silently** rather than
  erroring — a stock build, missing every fork fix, that looks perfectly
  healthy.

  The xtensa example harness did need two: `DmaRxBuf::new`/`DmaTxBuf::new` take
  `DmaAlignedMut` now (the alignment is proven in the type, and `dma_buffers!`
  still yields plain slices), and m5stack-core's `sw_int` exposes the
  `FROM_CPU_INTRn` singletons as `intr0`/`intr1`.

  The two `[patch]` tables collapse back to one. The second existed only to
  override m5stack-core's own esp-hal pin from a distinct `www.github.com`
  URL, because cargo refuses a same-URL rev override; m5stack-core now pins
  this same rev, so there is nothing left to route around.

- **`Ui::init` no longer knows PARTIAL vs DIRECT.** One constructor takes
  [`display::Buffers`]: `Buffers::partial` (SPI stripes) or `Buffers::full`
  (scan-out frames). `init_direct` and `lvgl_disp_init_direct` are gone.
  Pointers are `NonNull<u8>`, not `&'static mut [u8]`.

- **ESP32-S31 C compile uses `riscv32-esp-elf-gcc` (newlib).** The crate-local
  `riscv-shim` headers are gone. Bindgen uses that GCC's sysroot.

- **`run_app*` and `Ui::run`-family are async again.** PR #8 made them blocking
  `fn -> !`, driven by `embassy_futures::block_on` — a documented 100%-CPU
  busy-poll. Reverted: `run_app`, `run_app_nav`, `run_app_nav_keypad`,
  `run_app_nav_keypad_events`, and `run_app_nav_encoder` are `pub async fn -> !`
  again, for pipelines whose flush wait doesn't block (host, non-blocking
  pipelines).

- **New split for a blocking flush wait or scan-out.** `Ui::refresh()` is the
  sole blocking step — `lv_timer_handler`, plus `scanout::wait_presented()` in
  DIRECT mode — called directly from the render thread, never from an async
  task. `Ui::run_events` / `run_events_nav` are the matching async event loops
  (widget setup, `View::update`, input waits), with no blocking LVGL call
  inside. On ESP the render thread runs an `esp_rtos::embassy::Executor` via
  `run_with_callbacks`, whose `Callbacks::on_idle` calls `Ui::refresh()` — so
  the blocking step and the async loop coexist without busy-waiting.

- **`Ui::bind` returns `Result<(), WidgetError>`**, not `Result<(), ()>` —
  propagates the real error from `view.create()` instead of discarding it.

- **esp-hal fork patch pinned to `418b74ac`**, which carries the lost-SPI-
  completion fix on esp32/esp32s2, and **m5stack-core to `cdf301b`** — the head
  of its PR #110 and the rev the full-stack HIL suite tested. Brings
  the CoreS3 black-panel fix -- the bus arbiter was overriding DC on GPIO35 in
  the display-only path, so the panel never left reset: black screen, clean
  transcript, flush ops still counting. Also brings that crate's own migration
  off `WaitiFlushSync`, a panel-side SPI bus-wedge fix, and the relaxation of
  its exact esp-hal pin, which cannot resolve beside a patch supplying 1.2.1 —
  cargo keeps a second copy and the error names `esp-riscv-rt`, a crate nobody
  in the chain touched. Dev-dependency only; re-pin to a `master` sha once
  #110 merges.

### Deprecated

- **`WaitiFlushSync`.** It parks the core with `waiti 0` for the whole 15-30 ms
  panel transfer, and under the split render loop that is the wrong shape
  entirely: the refresh blocks from the executor's idle hook, so parking there
  halts the whole scheduler rather than only the render thread. It also has a
  lost-wakeup window that `SemaphoreFlushSync` does not. Register
  `SemaphoreFlushSync` (feature `rtos-sem`) instead; `WaitiFlushSync` remains
  only as the fallback for an application that links no scheduler.

- **The stock board harness now registers a `FlushSync`.** Only `threaded` did,
  so every other mode silently fell back to `WaitiFlushSync` and parked the
  core -- the harness logged `no FlushSync registered` and nobody was
  listening. Stock now registers `SemaphoreFlushSync::leak_isr()` (its flush
  runs on an `InterruptExecutor`, so the give is in interrupt context);
  `threaded` keeps `leak_thread()`.

### Fixed

- **Image assets get the RISC-V hard-float ABI — `oxivgl-build` 0.1.1 → 0.1.2,
  with oxivgl's requirement tightened to match.** `ImageConfig` compiled the
  generated C without `-march=rv32imafc -mabi=ilp32f`, so on the ESP RISC-V
  targets the asset came out soft-float and rust-lld refused the final link:
  "cannot link object files with different floating-point ABI". `oxivgl-sys`
  already passes the pair for LVGL's own sources, and an image asset lands in
  the same binary, so it has to match. The flags key off `TARGET`, not `cfg!`,
  because a build script runs on the host.

  The fix reached the helper without a version bump, and 0.1.1 was already on
  crates.io without it. Workspace and CI builds resolve `oxivgl-build` by path,
  so they compiled the fixed source and stayed green — the failure was
  reachable only by a consumer resolving from the registry, which is the one
  configuration neither the workspace nor CI builds. A path dependency cannot
  verify what the registry will serve.

- **The benchmark heap gate judges contiguity, not just a total.** It compared
  `lv_mem_monitor`'s `free_size` — a *sum* — against 64 KiB, so a heap holding
  plenty of memory in small pieces passed and the run then died on a single
  allocation. LVGL slices a layer into `LV_DRAW_LAYER_SIMPLE_BUF_SIZE` chunks
  (`lv_refr.c` derives the row count from it), so that constant is an upper
  bound on any one layer-buffer request — and the gate now **asks the registered
  draw-buffer allocator for exactly that**, rather than reading a figure. Which
  allocator serves layer buffers depends on configuration: `reserve_pool` routes
  them to the Rust heap, so a number read from LVGL's pool would have passed in
  precisely the failing case. A new `BenchmarkError::FragmentedHeap` reports it
  separately, because adding memory does not fix fragmentation — a smaller chunk
  does. `InsufficientHeap` also carries the largest block now, so a refused
  caller can tell shortage from fragmentation. Observed on an ESP32 at 39,172 B
  free with no 23,760 B block, and in ordinary page navigation, not only the
  benchmark.

- **A failed draw-buffer allocation no longer stalls the render thread.**
  `lv_draw_layer_alloc_buf` treats a failure as transient — it logs and returns
  NULL — and `draw_buf_flush` then retries forever, before `disp->flushing` is
  set, so no flush is ever issued: one refusal hangs rendering with no assert and
  no panic. `mem::declare_pool_internal()` opts an application into retrying from
  LVGL's own heap. On an ESP32 running the benchmark that heap held a 33,568 B
  block, unused for the whole stall, while the Rust heap had 35,080 B free and no
  contiguous 23,760 B. Opt-in, because declaring it with a PSRAM pool would
  re-open the DMA hazard the guard exists to prevent.

- **LVGL's log channel is no longer silent on release builds.** The embedded
  `lv_log_register_print_cb` bridge discarded LVGL's level and emitted every
  message as `debug!`, so `log`'s `release_max_level_info` deleted the whole
  channel — `LV_LOG_ERROR` and `LV_LOG_WARN` included — from the image. It now
  maps the level. This matters because LVGL reports some failures by warning and
  retrying rather than asserting: "Allocating layer buffer failed. Try later" was
  unobservable, turning a diagnosable stall into a silent hang.

- **`demo::benchmark` no longer refuses boards that have the memory.** The
  runtime gate required 128 KiB free, a figure taken from LVGL's
  `lv_demo_benchmark.c` — where it is a `#warning` recommendation about
  `LV_MEM_SIZE`, not a requirement, and not about free heap. Applied as a hard
  precondition it locked out every ESP32-class board, including the one #11 was
  opened for: an ESP32 with 71,884 B free and an ESP32-S3 with 88,312 B were
  both refused while completing every scene. Measured peak is 44,404 B and
  48,292 B; the gate is 64 KiB now, ~1.3x the larger.

- **`SemaphoreFlushSync` waited for a flush completion forever.** `wait()`
  passed `None` to `take()`, so a completion that never arrived hung the UI
  permanently — observed on an ESP32 under sustained load, the panel frozen
  mid-frame for 100+ s while every other task kept running. It is bounded at
  three times the transfer's own 300 ms ceiling now, and the expiry is logged,
  so a lost completion costs one frame and announces itself instead of stopping
  the display. This bounds the symptom; it does not explain it. With the bound
  compiled in, a board wedged again without the bound ever firing, so the render
  thread was not in that wait at all.

- **The demos' memory guards could not see a runtime pool.** Both LVGL demos
  gate on `LV_MEM_SIZE` (`lv_demo_widgets.c` at 38 KB, `lv_demo_benchmark.c` at
  128 KB), and the benchmark `#error`s without the widgets demo, so both gate
  the benchmark. That test was right when `LV_MEM_SIZE` was the whole heap; with
  `lv_mem_add_pool` it is the primary plus whatever is registered later, capped
  by `LV_MEM_POOL_EXPAND_SIZE`. A board with a small internal primary and a
  PSRAM overflow -- the shape `mem::reserve_pool` exists to create, and the only
  one that fits beside ESP32's link-asserted main-stack floor -- was refused
  while having the memory. Both guards are now widened to
  `LV_MEM_SIZE + LV_MEM_POOL_EXPAND_SIZE`, which judges single-pool builds
  exactly as before, since that define is 0 there. On ESP32 the primary must
  stay small regardless: moving `lv_init`'s objects into uncached PSRAM costs
  13.7 ms per page flip, measured.

- **The demo sources could go silently missing.** `LV_BUILD_DEMOS` was read by
  scanning `lv_conf.h` as text, so a value arriving through an `#include` was
  invisible and the demos were simply not compiled -- surfacing as an undefined
  reference at link, nowhere near the configuration that caused it. The value
  now comes from the generated bindings, where the preprocessor has already
  resolved every `#include` and `#if`. Relatedly, `rerun-if-changed` covered
  only the configuration directory, so an `lv_conf.h` that includes a shared
  fragment was not rebuilt when that fragment changed; bindgen's
  `CargoCallbacks` now registers every header it opens.

- **Config directories only rebuilt when `lv_conf.h` changed.**
  `oxivgl-sys` compiles every `.c` file next to the application's `lv_conf.h` —
  the mechanism that lets an application add sources outside `lvgl/src` — but
  only `lv_conf.h` itself was declared with `cargo:rerun-if-changed`. Adding or
  editing one of those sources therefore changed nothing until an unrelated
  edit forced the build script to rerun. The whole directory is now watched.

- **Split render loop spun instead of sleeping whenever LVGL was idle.**
  `lv_timer_handler` returns `LV_NO_TIMER_READY` (`0xFFFFFFFF`) when no timer is
  pending — a sentinel, not a delay. `Ui::timer_handler` added it straight to
  the clock, which wraps to `now - 1`: a deadline in the *past*.
  `earliest_wake` then floors that to `now + 1 ms`, so the split loops treated
  "LVGL has nothing to do" as "due immediately" and re-entered
  `lv_timer_handler` roughly a thousand times a second. Only the split loops
  were affected; the combined loops clamp with `delay.min(cfg.max_idle_ms)` and
  never saw it. The delay is now clamped to `LV_DEF_REFR_PERIOD` before it
  becomes a deadline, in a `due_after` pure function covered by two tests.

- **`scanout::wait_presented()` is now actually called.** It was dead code
  (zero callers), leaving DIRECT mode's refresh unthrottled; it is now wired
  into `Ui::refresh()`.

## [0.8.0] — 2026-08-22

### Added

- **`FlushSync` — the flush wait is injected rather than hardcoded** (#1).
  `flush_wait_cb` runs on LVGL's synchronous C stack, so the render task must
  block rather than `.await`. Which primitive is available depends on the
  scheduler the application links, so oxivgl takes it as a parameter.
  `WaitiFlushSync` (default) blocks with `waiti 0`, which **parks the core** for
  the whole 15–30 ms transfer — nothing runs but ISRs. `SemaphoreFlushSync`
  (`rtos-sem`) blocks in the scheduler instead. On a Fire27 with a 10 ms probe
  task, that is 65–70 wakeups/s at 5872 µs mean lateness against **100/s at
  84 µs**, at identical flush throughput. `rtos-sem` pulls
  `esp-radio-rtos-driver`, an interface crate rather than a scheduler, so oxivgl
  stays RTOS-agnostic. See `docs/render-pipeline.md`.

- **`Ui` — display setup separated from the render loop** (#1). `Ui::init`
  creates the display and registers the callbacks; `Ui::run` / `Ui::run_nav`
  drive the loop. `run_app*` did both, forcing the loop to live wherever setup
  happened — an application wanting it on a specific thread had to bypass the
  pipeline. Also exposes `Ui::wait_ready` and `Ui::timer_handler`.

- **`RenderConfig`** (#1) — `with_target_fps(fps)` and
  `with_update_period_ms(ms)`. `View::update` polls independently of the redraw
  rate.

- **`display::set_refresh_period(ms)`** — retune LVGL's redraw timer at runtime
  instead of through `lv_conf.h`, which the application owns but shares across
  everything it builds.

- **`example_main_threaded!` and the `perf-probe` feature.** Render loop and
  panel flush on separate esp-rtos threads under an application-owned priority
  ladder (`examples/common/src/sched.rs`); `perf-probe` adds a latency probe and
  a throughput line. `widget_scale10` is the demonstrator.

- **`oxivgl-build::emit_identity_mark`** — stamps a git build mark into
  `app_desc!()`'s version field, so a host can read off flash which image a
  board runs.

### Changed

- **The render loop paces on the delay `lv_timer_handler` returns**, bounded by
  `RenderConfig::max_idle_ms`, instead of a fixed `4 × (lv_timer_handler + sleep
  LV_DEF_REFR_PERIOD/4)` per `update()` (#1). The old cadence cost a refresh
  period *plus* render time per cycle. **This changes loop timing for every
  existing `run_app` caller** — the signatures are unchanged and all 196
  examples build untouched.

- **Examples move to m5stack-core 0.6.0 and esp-hal 1.1.2.** The esp32s3 PAC
  renamed `USB0` and `EXT_WAKEUP1`, which the previously pinned esp-hal rev
  predates, so the cores3 example build stopped compiling inside esp-hal itself
  (`Cargo.lock` is not committed, so CI re-resolves every run and picked the
  rename up on its own; fire27 was unaffected). Both oxivgl and m5stack-core now
  name the *same* esp-hal fork rev — a git source is identified by its
  specifier, so a branch on one side and a rev on the other would resolve two
  copies and break the link-time `esp_rtos_semaphore_*` registration.
  Examples-only: the published library depends on neither.

- **CI moved to Forgejo**; the GitHub repository is now a read-only mirror.

- **`oxivgl-build` 0.1.0 → 0.1.1**, with oxivgl's requirement tightened to
  match: `build.rs` calls `emit_identity_mark`, which 0.1.0 lacks.

### Fixed

- **`with_target_fps` capped idling at the whole refresh period** while the
  default caps at a quarter. `lv_timer_handler` runs *before* the loop sleeps,
  so a cap equal to the period makes a cycle cost `period + render_time` and the
  achieved rate fall short by however long drawing takes. Measured on CoreS3 at
  31 fps with a 10 ms cap against 19 fps at 50 ms.

- **No `FlushSync` registered now warns once**, at flush-task start rather than
  on the per-flush path.

### Known limitations

- **`--ensure-image` cannot verify a flashed image.** The board reports
  `app_elf_sha256` as zeros while the image carries a real hash, so the guard
  reports "flash did not take" on a flash that worked. Use `--capture` and treat
  the mode string in each stats line as the fingerprint.

## [0.7.0] — 2026-07-23

### Added

- **`EncoderIndev` — owning LVGL ENCODER input device** (#127), the three-input
  analogue of `KeypadIndev`. One interaction set (turn−, turn+, press) drives
  *both* focus navigation and in-place value editing, because LVGL owns the
  navigate ↔ edit toggle — the classic three-button embedded idiom (M5Stack
  Fire buttons, CoreS3 touch zones) or a rotary encoder. `EncoderState` is a
  lock-free cell an input producer writes:
  - `turn(steps)` — signed step delta; deltas accumulate, so a multi-tap event
    maps straight to its count (a double-tap `+` is `turn(2)`);
  - `click()` — one short click (enter edit / confirm / click a button);
  - `long_press()` — a **direct route** for a pre-decoded long press that
    toggles edit mode on the focused group (the only way to *leave* edit in a
    multi-object group). It exists because the M5Stack input stack (and
    `async-button`) hands the app finished `Long` events, never held edges, so
    LVGL cannot re-derive the long press from a hold.

  Every producer call fires an **integrated wake signal**, so the event-driven
  loop `run_app_nav_encoder` reads the instant the LVGL task is scheduled — no
  ~30 ms read-timer latency and no separate signal to wire. New example
  `menu_encoder.rs`, driven on hardware by the board's three buttons (M5Stack
  Fire physical buttons / CoreS3 touch-strip zones) through the shared harness;
  `EncoderIndev`/`EncoderState` are re-exported from the prelude.

  Follows LVGL's standard encoder edit model: a short press enters edit (or
  confirms / clicks a button), a long press leaves edit. This refines issue
  #127's prose, which described a short press leaving edit.

- **`Group::is_editing()`** — reports whether a focus group is in edit vs
  navigate mode (`lv_group_get_editing`). Lets a UI show the current encoder
  mode; used by `menu_encoder` for a live NAVIGATE/EDIT indicator.

## [0.6.1] — 2026-07-21

### Fixed

- **Transient per-frame render scratch no longer leaks into a PSRAM pool**
  (#124). The software renderer allocates a scratch buffer per draw op, every
  frame — draw-task descriptors (`lv_draw_add_task`), scanline masks (arc, line,
  fill, border, triangle, rect-mask), box-shadow blur/mask buffers, and image
  mask/transform buffers — through a plain `lv_malloc`/`lv_free` with no callback
  hook (unlike draw buffers). Once a runtime pool was registered this scratch
  became eligible to land in it; when the pool is PSRAM, serving that per-frame
  churn against PSRAM-resident TLSF metadata halved the meter-screen render on
  ESP32 (16 → 7 FPS, measured downstream). `oxivgl-sys` now patches the SW draw
  sources to route these allocations through
  `oxivgl_render_scratch_{malloc,zalloc,free}`, which keep them in internal DRAM
  while a pool is active — the direct analogue of the existing draw-buffer guard,
  extended from pixel buffers to all transient render scratch. So the whole
  render hot path stays internal while the persistent widget tree lives in PSRAM,
  making render cost track dirty-region complexity rather than total UI size.
  The radius/circle mask cache (`lv_draw_sw_mask.c`), read per-scanline every
  frame by arc, rounded-rect, border and shadow draws, is routed too — its
  alloc/free sites are all self-contained in that file, so it is as safe to route
  as the per-frame scratch. LVGL's gradient cache (`lv_draw_sw_grad.c`) is left on
  LVGL's allocator: gradient-only and cross-function with multi-path frees. With
  no pool registered (or under `LV_STDLIB_CLIB`) the calls delegate straight to
  LVGL's allocator, so behaviour is unchanged. Requires `oxivgl-sys 0.2.4`.

## [0.6.0] — 2026-07-20

### Added

- **ESP32-S3 (M5Stack CoreS3) support** (#119). New `esp32s3` library feature —
  `src/` is chip-agnostic (generic over `DisplayOutput`), so it is a one-liner.
  The example harness now bring-ups both boards through the
  [`m5stack-core`](https://github.com/emobotics-dev/m5stack-core) BSP and picks
  one with the `fire27` / `cores3` cargo feature; the board's input model
  (Fire27 keypad vs CoreS3 touch) is selected automatically. `run_cores3.sh`
  flashes the S3. HIL-validated on both boards.
- `oxivgl::mem` — register a memory region with LVGL's heap at run time
  (`reserve_pool`, `reserve_pool_raw`, `MemError`). Lets LVGL's heap live in
  PSRAM, whose base address is not known at compile time: on ESP32-S3 it moves
  with the binary's rodata size, so `LV_MEM_ADR` cannot name it. Available only
  under `LV_USE_STDLIB_MALLOC = LV_STDLIB_BUILTIN`; the module is not compiled
  otherwise, because the CLIB backend implements `lv_mem_add_pool` as a no-op
  returning NULL and would accept a pool while silently ignoring it.
- `examples/psram_pool.rs` plus the `example_main_psram!` harness macro —
  end-to-end demonstration, validated on Fire27 hardware.
- `run_tests.sh pool` — asserts a reserved pool actually reaches LVGL's heap and
  that draw buffers stay outside it.
- **Leak detection now covers LVGL's own C heap**, not just the Rust side
  (#118). Every leak test additionally asserts on
  `lv_mem_monitor().total_size - free_size`, so a wrapper whose `Drop` stopped
  calling `lv_obj_delete` now fails the suite — previously it passed, because
  the wrapper struct itself was freed and LVGL's heap is invisible to a Rust
  `#[global_allocator]`. Gated on `LV_STDLIB_BUILTIN`, under which
  `lv_mem_monitor` reports real figures; compiled out under CLIB rather than
  degrading to an assertion that can only pass. A negative control
  (`leak_negative_control_forgotten_obj`) leaks an `lv_obj` per iteration and
  requires the assertion to fire. Both heaps assert an exact zero with no noise
  floor, and the sensitivity is itself tested: a leak of one byte per
  iteration, and the smallest allocation LVGL can make, are each required to
  fail.

### Changed

- **The example harness was ported to the `m5stack-core` BSP** (#119),
  replacing ~400 lines of hand-rolled Fire27 SPI/GPIO/button bring-up with the
  BSP's `Board::split` + `board::display` + input/console/heap loops. The public
  `example_main!` / `_nav!` / `_psram!` macros are unchanged, so no example file
  changed. LVGL-in-PSRAM now routes through the BSP's `mem::psram_split`.
  Library-only users are unaffected — the BSP is an example dev-dependency.
- **Local, CI, and example builds now compile against the emobotics `esp-hal`
  fork** via a workspace `[patch.crates-io]` at a pinned rev (#119): the BSP's
  DMA display flush needs its SPI/DMA fixes, and stock ESP32 PDMA wedges after
  the first frame. This does **not** affect crates.io consumers of the library —
  `cargo publish` strips `[patch]`, and oxivgl's own dependency on `esp-hal`
  stays a plain crates.io version, so a downstream `cargo add oxivgl` resolves
  stock esp-hal with no fork and no git sources.
- **Bundled `lv_conf.h` files now select `LV_STDLIB_BUILTIN`** instead of
  `LV_STDLIB_CLIB`. This changes where LVGL allocates: from the Rust global
  allocator to LVGL's own static TLSF pool sized by `LV_MEM_SIZE`. Applications
  that copied `examples/conf/lv_conf.h` or `oxivgl-sys/default-conf/lv_conf.h`
  should size `LV_MEM_SIZE` for their workload — it is a real static array, and
  too small a value now fails allocations rather than falling back to the system
  heap.
- **`LV_ASSERT_HANDLER` now panics** (`oxivgl_lv_assert_handler`) instead of
  LVGL's default `while(1);`. Spinning turned every assertion — a failed
  allocation, a NULL object — into an indefinite hang with no message and no
  backtrace; downstream traced a recurring-freeze class to exactly this.
  Applications keeping their own handler are unaffected: the symbol is prefixed
  precisely so it cannot collide with an unprefixed `lv_assert_handler`.
- When a runtime pool is registered, LVGL's draw buffers are routed through the
  Rust global allocator so they cannot be served from that pool. TLSF pools are
  fungible, and a draw buffer in PSRAM is unreachable by the ESP32's DMA engine.

### Fixed

- `tests/leak_check.rs` did not compile: two hand-declared libc externs
  (`write`, `open`) diverged from their real signatures, which newer rustc
  rejects. Its module docs also claimed to track LVGL's C heap — a Rust
  `#[global_allocator]` never observes it under either allocator backend.
- `translation::add_static` now documents that it must be called once per pack.
  Each call allocates on LVGL's heap and LVGL exposes no per-pack removal, so
  repeated registration grows the heap without bound. Surfaced by the new
  C-heap coverage, which measured the old `leak_translation` body — registering
  inside its loop — leaking one `lv_translation_pack_t` (72 bytes) per
  iteration while the Rust-side balance stayed clean.

## [0.5.0] — 2026-06-14

### Added

- **POINTER (touchscreen) input device** (#111). `PointerIndev` is the
  direct-touch analogue of `KeypadIndev`: a view can be navigated by tapping a
  widget at a coordinate, not only via focus keys. It is fed in oxivgl's own
  vocabulary — raw `(x, y)` coordinates — via either a lock-free `PointerState`
  cell (`PointerIndev::new`) or a polling closure (`PointerIndev::new_with`,
  e.g. `PointerIndev::new_with(|| ft6336u::read_touch())`). No BSP/MCU/driver
  type is involved, so it stays portable across boards. Both `PointerIndev` and
  `PointerState` are re-exported from the prelude.
- **Keypad hold-to-repeat** (#111). `KeypadIndev::with_repeat(after, every)` —
  while a key is held (the *held* model), LVGL re-sends it to the focused group
  first after `after`, then every `every`, for value/setpoint editing. A thin
  pass-through to LVGL's `long_press_time` / `long_press_repeat_time`.
- **Example** `touch_setpoint` — a setpoint editor combining both: hold `-`/`+`
  to repeat (keypad) and tap a preset to jump the value (touch).

### Changed

- **Built-in font constants are now gated to the faces enabled in `lv_conf.h`**
  (#106). `src/fonts.rs` previously referenced every `lv_font_montserrat_*`
  (8–48), the DejaVu Persian/Hebrew face, and both Source Han CJK faces
  unconditionally, so disabling *any* of them in an application's `lv_conf.h`
  broke `oxivgl`'s own compile (`cannot find value …` deep in the bindings) —
  forcing every app to ship ~400 KiB of fonts it may not use. `oxivgl-sys`
  (now **0.2.2**) reports which faces the LVGL build exposed, and each `Font`
  const is gated behind a `font_*` cfg derived from that report. Apps can now
  set `LV_FONT_* 0` to drop unused faces; referencing a disabled face is a
  plain "cannot find value" error pointing at the app's own code. Requires
  `oxivgl-sys >= 0.2.2`. (The previous `fonts` module docs claiming a *linker*
  error and "no code-size cost" were wrong and have been corrected.)

### Fixed

- **Text setters no longer silently truncate at 127 bytes** (#105). Every
  `&str`-taking setter — `Textarea::{set_text, add_text, set_placeholder_text}`,
  `Label::text`, `Checkbox::text`, `List::{add_text, add_button}`,
  `Msgbox::{add_title, add_text, add_footer_button}`, `Table::set_cell_value`,
  `Win::add_title`, `Menu::page_create`, `Label::set_translation_tag`, and the
  `Label::bind_text_map` updater — previously copied through a fixed `[u8; 128]`
  stack buffer and dropped everything past 127 bytes with no error. They now
  pass the full string through a heap-backed NUL-terminated temporary (LVGL
  copies it internally), so text of any length is rendered verbatim. This also
  removes 15 per-call 128-byte stack temporaries from widget construction.

### Deprecated

- **`Label::text_long`** — `Label::text` is now itself uncapped, so the two are
  identical. `text_long` remains as an alias and will be removed in a future
  release; call `text` directly.

## [0.4.0] — 2026-06-10

### Added

- **Resource diagnostics (`diag` module).** `census()` walks a widget subtree
  and reports object count + nesting depth (with an estimated-heap-bytes
  coefficient); `Budget` / `assert_budget` enforce per-view ceilings;
  `ResourceProbe` (host default `NullProbe`) is a pluggable hook for live
  on-target heap/stack figures. See `docs/memory-tuning.md`.
- **`Style::new(|s| …)`** — one-call shared-style constructor collapsing
  `StyleBuilder::new()` + setters + `.build()`. `add_style` `Rc`-retains the
  style, so a built `Style` may be applied across many widgets and the handle
  dropped (build-and-forget).
- **`StyleBuilder` parity methods**, so every shareable style property has a
  shared-style path: `pad_hor`, `pad_bottom`, `pad_column`, `pad_row`, `size`,
  `clip_corner`, `text_align`, `base_dir`, `radial_offset`, `line_opa`,
  `arc_rounded`, `blur_radius`, `blur_backdrop`, `radius_circle`, and the
  `bg_image_recolor` / `bg_image_recolor_hex` / `bg_image_recolor_opa` family.
- **Background-image wrappers on `Obj`**: `style_bg_image_src` (image
  descriptor), `style_bg_image_recolor[_hex]`, `style_bg_image_recolor_opa`.
- **Guide** `docs/memory-tuning.md` — measuring and reducing heap/stack on
  widget-heavy UIs.
- **Examples** `shared_styles1` (a style guide built from shared styles) and
  `widget_bar8` (recolored background image).

### Deprecated

- **49 inline `style_*` setters on `Obj`.** Each inline setter allocates a
  per-object local style; build a shared `Style` (`Style::new`) and apply it
  with `add_style` to amortize to one property buffer at scale — a heap *and*
  style-refresh-compute win wherever a treatment repeats. Transforms and
  image-content setters are intentionally not deprecated (per-instance /
  dynamic). See `docs/memory-tuning.md`.

### Changed

- All bundled examples migrated off inline setters to shared `Style` +
  `add_style` (verified pixel-identical via before/after screenshots).

## [0.3.4] — 2026-06-04

### Fixed

- **Toasts intermittently invisible in PARTIAL render mode (ESP32).** A passive
  toast on an otherwise-static screen could silently fail to appear — worst on
  the first cold boot — because `lv_layer_sys()` is not composited reliably onto
  passive redraws in PARTIAL mode. Toasts now render on the **active screen**
  (or the modal backdrop while a modal is open), an ordinary child of the normal
  widget tree that composites as reliably as any other widget. `Navigator`
  re-parents the toast onto the current topmost surface across
  `push`/`replace`/`pop` and modal open/dismiss, so the public contract is
  unchanged: it persists across page switches, stays above any modal, and stays
  passive. Supersedes the earlier `lv_layer_sys()` approach and its
  repaint-window mitigation (which only reached ~91% on hardware). Public API is
  unchanged — only the rendering surface and reliability.

### Changed

- A toast now follows the active screen, so an *animated* screen transition
  slides the toast with the incoming page (instant loads — the default — are
  unaffected). Previously the toast sat on the system layer and stayed fixed
  during transitions.

## [0.3.3] — 2026-06-03

### Added

- **`navigator::post_toast_with`** — post a cross-task toast by handing the
  render loop a `Send` *builder closure* instead of a `View` value. The view is
  constructed render-side, so it need not be `Send` — which lets a toast store
  its widget wrappers (the leak-free pattern, where `Drop` frees the style
  `Rc`s) even though those wrappers are `!Send`. `post_toast` is now thin sugar
  over it for trivial `Send` views. Unblocks posting real styled toasts from
  background tasks and from `.on(event)` closures that cannot return a
  `NavAction`.

## [0.3.2] — 2026-06-03

### Changed

- **Toast timeout type is now `core::time::Duration`** instead of
  `embassy_time::Duration`. The value was always collapsed to a `u32`
  millisecond count internally, so the `embassy_time` type was pure ceremony
  that forced every consumer of a *timed* toast to add an `embassy-time`
  dependency. Affected public API: `Navigator::show_toast`,
  `navigator::post_toast`, and `NavAction::ShowToast` / `NavAction::show_toast`.
  Callers now write `Some(Duration::from_secs(3))` with the dependency-free,
  no_std `core` type. `embassy-time` remains an internal dependency (render-loop
  timers, tick source) but no longer appears in the public toast signature.

## [0.3.1] — 2026-06-03

### Fixed

- **Invisible toasts in PARTIAL render mode (ESP32).** A toast raised before the
  first navigation (e.g. a "No SD card" boot warning) stayed invisible until the
  user happened to switch pages. `Navigator::push_root` now builds the root view
  on its own loaded screen — which arms `lv_layer_sys()` compositing from boot —
  and `show_toast` invalidates the toast container so it is flushed even without
  an accompanying navigation event. Verified on hardware. (No effect on host /
  SDL, which uses FULL/DIRECT rendering and never exhibited the bug.)
- **Rapid toasts collapsing to only the last one.** Toasts requested in quick
  succession were created and destroyed within a single render iteration and
  never drawn. Timed toasts now queue and play back sequentially (bounded FIFO),
  each shown for its full duration; persistent (`None`) toasts supersede the
  active toast and clear the queue. `dismiss_toast` advances to the next queued
  toast. Public API is unchanged — only behavior.
- **`Navigator::pop` back to the root** now loads the root's own screen via the
  normal path; the default-screen fallback became an unreachable defensive guard.

### Added

- **Example** `toast_hil_demo` — minimal navigator app that raises a persistent
  toast before any navigation, used to verify the fix on real ESP32 hardware.

## [0.3.0] — 2026-06-02

### Added

- **Keypad input device.** `KeypadState` + `KeypadIndev` — a safe LVGL `KEYPAD`
  indev fed by the application, for focus-navigated menus driven by hardware
  buttons or on-screen / touch keys. Two producer models:
  - *Held* — `KeypadState::press(key)` / `release()`; LVGL derives
    long-press/repeat (raw momentary buttons).
  - *One-shot* — `KeypadState::send(key)`; each event is exactly one focus step
    with no LVGL-side repeat, for input drivers that already decode
    debounce/long-press/repeat. Backed by a lock-free single-producer ring.
- **Event-driven, poll-free input.** `KeypadIndev::new_event` (LVGL
  `LV_INDEV_MODE_EVENT`, no read timer) + `read()` to drain on demand;
  `KeypadState::has_pending`. The device is read only when the application
  signals an event — nothing is polled.
- **Navigator focus routing for full-screen views.** Each active view's
  `View::input_group()` is now bound on `push` / `pop` / `replace` (previously
  modal-only), so a whole page — not just a modal — can be keypad-navigated.
- **Run-loop keypad entry points.** `view::run_app_nav_keypad` (TIMER mode) and
  `view::run_app_nav_keypad_events` (EVENT mode + async `wake` closure that races
  the inter-tick sleep for near-instant, poll-free input).
- `EventCode::RELEASED` (LVGL touch-up edge).
- Prelude re-exports `KeypadState` and `KeypadIndev`.
- **Example** `menu_keypad` — a focus-navigated menu driven by on-screen keys
  (host SDL); the same code is driven by the front-panel buttons on ESP32.

## [0.2.1] — 2026-05-31

### Added

- **Default toast geometry and shadow.** `show_toast` now positions
  the container as a bottom-anchored floating card — full sys-layer
  width, symmetric `TOAST_MARGIN_PX` (2 px) inset on left / right /
  bottom, height hugging content, plus a soft symmetric shadow
  (`TOAST_SHADOW_WIDTH_PX = 12`, `TOAST_SHADOW_OPA = 80`) to reinforce
  the elevated look. Views may still override on the container in
  `create`. New public constants in `navigator`.

## [0.2.0] — 2026-05-31

### Added

- **Global passive toast overlay.** `Navigator::show_toast` / `dismiss_toast` /
  `tick_toast`; `NavAction::{ShowToast, DismissToast}`. Lives on `lv_layer_sys()`,
  persists across push/replace/pop, input-transparent by contract,
  navigator-owned auto-dismiss.
- **Post toasts from any task.** Free functions `post_toast<V: View + Send>` and
  `post_dismiss_toast` enqueue into a library-owned channel drained by
  `run_app_nav` — no draining view required.
- **OSD-style modal support.** Click-absorbing backdrop on `lv_layer_top()`
  (was specified, now implemented). `View::input_group() -> Option<GroupRef>`:
  when `Some`, the navigator swaps focus into the modal's group on open and
  restores the previous default group + per-indev bindings on dismiss.
- `Group::as_ref`, `GroupRef::set_default`, `GroupRef::assign_to_keyboard_indevs`.

### Changed

- **Breaking:** `View::register_events(&mut self)` renamed to
  `register_events_on(&mut self, container: &Obj<'static>)`. The default attaches
  the trampoline to `container` (the navigator-supplied target) rather than
  `lv_screen_active()`.

  *Migration:* rename the override and add the `_container` parameter; bodies
  typically don't need to change. Overrides that just called the old default can
  be deleted — the new default is correct for screens and modals alike.

### Fixed

- Modal `register_events` no longer attaches handlers to the *background view's*
  screen (where they dangled after the next push/pop). The new
  `register_events_on(container)` default routes correctly for every overlay.

## [0.1.2] — 2026-05-06

### Fixed

- docs.rs build: the v0.1.1 fix was incomplete — docs.rs has no network
  access at build time, so `oxivgl-sys` could not download the LVGL
  source. Now under `DOCS_RS=1`, `oxivgl-sys` uses a pre-generated
  `bindings_docsrs.rs` (committed in the crate) and skips the LVGL
  download + cc compilation entirely.

## [0.1.1] — 2026-05-06

### Fixed

- docs.rs documentation build: `oxivgl-sys` now falls back to a bundled
  `default-conf/lv_conf.h` under `DOCS_RS=1` (the workspace
  `.cargo/config.toml` is unavailable on docs.rs), and `oxivgl/build.rs`
  skips image asset compilation in the same environment.

## [0.1.0] — 2026-04-09

Initial public release.

### Added

- Safe `no_std` Rust bindings for LVGL v9.5 on ESP32 (Xtensa) and host (SDL2).
- 37 type-safe widget wrappers covering all major LVGL widget categories.
- `View` trait with `create`/`update`/`on_event` lifecycle for building screens.
- `Navigator` with `NavAction` for multi-screen push/pop/replace navigation.
- `StyleBuilder` two-phase pattern enforcing compile-time lifetime safety.
- Animation helpers (`Anim`, `AnimTimeline`) tied to widget lifetimes.
- `DisplayOutput` trait and DMA flush pipeline for ESP32 hardware displays.
- 171 ported LVGL examples (zero `unsafe` in user code).
- 624 automated tests: unit, doc, integration, leak detection, and visual regression.

### Known limitations

- Observer examples 4–6 deferred (need animation/timer callbacks in observer context).
- GIF and IME_PINYIN widgets not yet wrapped (v9.5 additions, no upstream examples).
- Lottie and ThorVG-based features (canvas vector drawing) intentionally out of scope
  (240 KB bloat, C++ runtime dependency).

### Breaking changes during pre-release development

- `View::create` changed from `fn create() -> Result<Self, WidgetError>` to
  `fn create(&mut self, container: &Obj<'static>) -> Result<(), WidgetError>`.
- `View::update` now returns `Result<NavAction, WidgetError>` instead of
  `Result<(), WidgetError>`.
- All 188 examples migrated to the evolved `View` trait.
