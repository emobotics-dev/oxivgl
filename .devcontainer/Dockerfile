# syntax=docker/dockerfile:1
# Devcontainer for oxivgl — the clco dev environment plus the *exact* toolchain
# CI builds with.
#
# Stage 1 is ci-images' esp-dev: esp-ci (the image oxivgl's CI runs in) plus
# the flashing and JTAG tools. Copying from it rather than running `espup
# install` here does two things, in order of importance:
#
#  1. **Devcontainer and CI become the same toolchain.** A local `espup install`
#     resolves whatever is current that day, so a green local build proved
#     nothing about CI (and vice versa). Copying from the image CI runs in
#     removes the drift by construction.
#  2. It turns a 10-30 min `espup install` into a layer copy.
#
# Keep this tag at the version ci.yml's esp-ci carries: ci.yml's host job
# checks that the two match. The tag is immutable (the runner fleet shares one
# podman store with forcePull=false, so a moved tag silently goes stale).
FROM registry:3000/emobotics/ci-images/esp-dev:v5 AS esp-toolchain

# Stage 2: the clco base container.
# Despite the image name this is NOT a Claude Code redistribution — it is the
# clco dev environment (source: emobotics/claude-container): fj/fj-ex, RTK, gh,
# adb and the clco conventions, with Claude Code installed via the official
# installer. Same base every clco repo's devcontainer uses.
FROM registry:3000/emobotics/claude-code:latest

USER root

# ── System packages (only what the base image lacks) ─────────────────
# Base already has: build-essential, pkg-config, libssl-dev, libsdl2-dev,
# python3, python3-pip, curl, ca-certificates, unzip, wget, gh, adb.
#
# libclang-dev/llvm-dev: bindgen for *host* builds (oxivgl-sys); the run_*.sh
#   scripts find it through llvm-config. Installed from the distro rather than
#   copied from stage 1 — a shared-library graph does not survive COPY --from
#   (conventions/containers.md §2).
# cmake: LVGL's build scripts.
# libudev-dev: espflash / probe-rs serial + USB enumeration.
# python3-venv: LVGLImage.py tooling.
RUN apt-get update && apt-get install -y --no-install-recommends \
        cmake \
        libclang-dev \
        llvm-dev \
        libudev-dev \
        python3-venv \
    && rm -rf /var/lib/apt/lists/*

# Python deps for LVGL's LVGLImage.py (image asset conversion).
RUN pip3 install --no-cache-dir --break-system-packages pypng lz4

# ── Toolchain, copied from esp-dev ───────────────────────────────────
# /opt/rustup: the esp toolchain (1.100.0.0, for host and every target) with the
#   whole esp-clang, which compiles LVGL's C for all three boards.
# /opt/cargo: cargo-llvm-cov, espflash and probe-rs.
# /opt/esp-llvm: the Xtensa boards' ld.lld (.cargo/config.toml names it) and ELF tools.
# /opt/esp-env.sh: the environment of all of these, sourced below.
# `-Zbuild-std` compiles core/alloc from source, so no prebuilt target std is
# needed — the toolchain and the linker are the whole requirement. No GCC.
COPY --from=esp-toolchain /opt/rustup     /opt/rustup
COPY --from=esp-toolchain /opt/cargo      /opt/cargo
COPY --from=esp-toolchain /opt/esp-llvm   /opt/esp-llvm
COPY --from=esp-toolchain /opt/esp-env.sh /opt/esp-env.sh

ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH="/opt/cargo/bin:${PATH}"

# Let claude write cargo caches at runtime; keep rustup world-readable.
RUN chown -R claude:claude /opt/cargo \
    && chmod -R a+rX /opt/rustup

# ── Environment, wired into .clco-env AND .bashrc ────────────────────
# .clco-env is sourced by tooling, .bashrc by interactive shells; both are
# needed or a build works in one context and fails in the other.
# /opt/esp-env.sh puts ld.lld on PATH, names the C toolchain (ESP_TOOLCHAIN=llvm) and the
# Xtensa linkers, and points LIBCLANG_PATH at esp-clang, as CI's image does; the host scripts (run_tests.sh, run_host.sh, run_docs.sh)
# switch to the native libclang through llvm-config themselves.
USER claude
RUN printf '%s\n' \
      'export RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo' \
      '. /opt/esp-env.sh' \
      | tee -a /home/claude/.bashrc >> /home/claude/.clco-env

WORKDIR /workspace
