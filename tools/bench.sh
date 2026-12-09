#!/usr/bin/env sh
set -eu
root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
cargo build --release -p velo_cli --manifest-path "$root/Cargo.toml"
export VELO_RUNTIME="$root/runtime"
for file in "$root"/tests/run/*.vl; do
    start="$(date +%s%N)"
    "$root/target/release/velo" check "$file" >/dev/null
    end="$(date +%s%N)"
    printf '%6d ms  %s\n' "$(( (end - start) / 1000000 ))" "$(basename "$file")"
done
