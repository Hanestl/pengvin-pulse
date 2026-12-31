#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
cargo build --locked --offline --release --target-dir target
out=dist/pengvin-pulse
mkdir -p "$out"
install -m644 mod.toml icon.svg README.md README.zh-CN.md target/release/libpengvin_pulse.so "$out/"
install -m644 .sdk/crates/pengvin-mod/LICENSE "$out/LICENSE-pengvin-mod"
printf "Local package: %s\n" "$out"
