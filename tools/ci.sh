#!/usr/bin/env sh
set -eu
cargo test --workspace --locked
./runtime/tests/run.sh
