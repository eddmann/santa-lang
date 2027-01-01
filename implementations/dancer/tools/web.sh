#!/usr/bin/env bash
# The playground runs one fresh, memory-limited instance per Worker.
set -eu
destination=${1:?Usage: web.sh path/to/dancer.wasm}
if [[ $destination != /* ]]; then destination="$PWD/$destination"; fi
cd "$(dirname "$0")/.."
target=wasm32-unknown-unknown
cargo rustc --locked --release --lib --target "$target" --crate-type cdylib -- \
    -C link-arg=--max-memory=268435456 -C link-arg=-zstack-size=8388608 -C strip=symbols
mkdir -p "$(dirname "$destination")"
cp "${CARGO_TARGET_DIR:-target}/$target/release/santa_dancer.wasm" "$destination"
