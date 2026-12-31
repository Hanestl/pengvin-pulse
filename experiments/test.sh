#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
out=target/pulse-test-layer
mkdir -p "$out"
flags=(-std=c11 -Wall -Wextra -Werror -O2)
cc "${flags[@]}" experiments/present.c -o "$out/fixture"
"$out/fixture"
cc "${flags[@]}" -fPIC -shared -pthread -Wl,-z,defs experiments/layer.c -o "$out/libpulse_measure.so"
cp experiments/pulse.json "$out/"
if [[ ${1:-} == --wayland ]]; then
  VK_LAYER_PATH="$PWD/$out" VK_INSTANCE_LAYERS=VK_LAYER_PULSE_measure timeout 15s vkcube --wsi wayland --width 240 --height 180 --c 150 --suppress_popups
fi
