#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source_root=$(realpath -e -- "${PENGVIN_SOURCE:-${XDG_DATA_HOME:-$HOME/.local/share}/PengVIn/current/source}")
if [[ ! -f "$source_root/crates/pengvin-mod/Cargo.toml" || ! -f "$source_root/Cargo.toml" ]]; then
    echo "Set PENGVIN_SOURCE to the PengVIn source workspace." >&2
    exit 1
fi
if [[ -L .sdk ]]; then
    if [[ $(readlink .sdk) != "$source_root" ]]; then
        echo "Existing .sdk points elsewhere. Check the SDK version before relinking." >&2
        exit 1
    fi
else
    ln -sT -- "$source_root" .sdk
fi
