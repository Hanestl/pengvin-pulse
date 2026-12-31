# PengVIn Pulse

[简体中文](README.zh-CN.md) · Linux · Native mod · v0.1.0 timing probe

Pulse starts with a measurement question: how closely does the host script tick follow the title frame rate? The top-right HUD reports **script callbacks, not display FPS**. Ctrl+F8 toggles the panel without resetting the sample window.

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

**TICK/s** is the rate over the last refresh block (at least 500 ms). **1%** is a single slow-tail boundary from the latest 1,024 eligible tick intervals, blank until 100 samples. The fill bar shows window occupancy. See [measurement notes](docs/validation.md) for interpretation and the manual XeFG comparison. Hardware sensors and generated-frame statistics are not part of this probe.
