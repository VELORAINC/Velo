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
mkdir -p "$stage/runtime" "$stage/stdlib"

cp "$root/target/release/velo" "$stage/velo"
cp -R "$root/runtime/include" "$stage/runtime/include"
cp -R "$root/runtime/src" "$stage/runtime/src"
cp -R "$root/stdlib/." "$stage/stdlib/"

asset="$dist/velo-linux-$arch.tar.gz"
tar -C "$stage" -czf "$asset" .
(cd "$dist" && sha256sum "$(basename "$asset")" > "$(basename "$asset").sha256")

printf 'Package: %s\n' "$asset"
printf 'Version: %s\n' "$version"
