# PengVIn Pulse

[简体中文](README.zh-CN.md) · Linux · v0.2.0 · Native mod

Three compact rows: AMD GPU and Intel CPU, fan RPM, then script timing and memory. The CPU reading is package temperature and total utilization, not watts. Missing data shows `--`. Ctrl+F8 toggles visibility; Ctrl+F9 resets the interval history.

**TICK/s is not display FPS.** 1% and 0.1% are slow-tail boundaries over at most 1,024 valid script intervals (minimum 100 / 1,000 samples). Gaps skip an interval rather than clearing the window. After 10 seconds without a ready callback, the next ready sample begins a new window. See [measurement notes](docs/validation.md).

## Settings

- Panel position: top left by default. Move to another corner if F3 overlaps.
- Diagnostics: enable the optional fourth row to see occupancy, coverage, gaps, unready episodes, resets and log status.
- Local diagnostic log: enabled by default. Every five seconds a background worker writes only timing counters and a timestamp in the host mod data directory. `pulse.log` and `pulse.log.1` are capped at 512 KiB each. Turning this off stops new writes, without deleting previous summaries. Nothing is uploaded.
- Fan mapping for IT8689 boards: CPU 1, OUT 2, BASE 3, FRONT 4. Check your wiring. With multiple AMD GPUs, the largest VRAM device is preferred.

## Install and update in PengVIn


In **Mods → Sources**, add `https://github.com/Hanestl/pengvin-pulse` (the repository, not a tag). Refresh, install **PengVIn Pulse** via the prebuilt package, then enable it. Later, refresh this same source and choose **Update** with the game closed. No Rust toolchain is needed. Do not install a second manual copy.

The catalog on `main` references a versioned Linux x86-64 GitHub Release with SHA-256 verification. This is third-party native code, not an official PengVIn release. Only install from a source you trust.

## Build offline

Use Rust 1.98+ with Cargo and a local PengVIn source workspace containing `pengvin-mod` 0.3.3 (ABI 1.9). Tested build toolchain: Rust 1.100.1. On a standard install:

```sh
./scripts/sdk.sh
cargo test --locked --offline
./scripts/package.sh
```

For a separate checkout run `PENGVIN_SOURCE=/path/to/source ./scripts/sdk.sh`. The ignored `.sdk` symlink resolves to a specific local source directory. Check compatibility before relinking after an upgrade. Only use a trusted SDK. No game files or SDK sources are included here.

## Try it

With the game closed, copy the entire `dist/pengvin-pulse` folder into your existing PengVIn mods directory. Enable **PengVIn Pulse** in Mods before launching. To revert, disable it in Mods. The package is disabled by default; the build never installs it.
