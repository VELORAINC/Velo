#!/usr/bin/env sh
set -eu
root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
out="$(mktemp)"
trap 'rm -f "$out"' EXIT HUP INT TERM
clang -std=c11 -Wall -Wextra -I "$root/include" "$root/tests/smoke.c" "$root"/src/*.c -o "$out"
"$out"
echo "runtime tests passed"
