#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="${1:-0.1.0}"

case "$(uname -m)" in
    x86_64|amd64) arch="x86_64" ;;
    aarch64|arm64) arch="aarch64" ;;
    *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

cargo build --release -p velo_cli --manifest-path "$root/Cargo.toml"

dist="$root/dist"
stage="$dist/velo-linux-$arch"
rm -rf "$stage"
mkdir -p "$stage/runtime"

cp "$root/target/release/veloc" "$stage/veloc"
cp "$root/runtime/velo_runtime.c" "$stage/runtime/velo_runtime.c"
cp "$root/runtime/velo_runtime.h" "$stage/runtime/velo_runtime.h"

asset="$dist/velo-linux-$arch.tar.gz"
tar -C "$stage" -czf "$asset" .
(cd "$dist" && sha256sum "$(basename "$asset")" > "$(basename "$asset").sha256")

printf 'Package: %s\n' "$asset"
printf 'Version: %s\n' "$version"
