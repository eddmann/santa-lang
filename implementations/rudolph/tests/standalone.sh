#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
cleanup() {
    for artifact in "$tmp/example.ll" "$tmp/example"; do
        if test -f "$artifact"; then unlink "$artifact"; fi
    done
    rmdir "$tmp"
}
trap cleanup EXIT
unset SANTA_RUDOLPH_GENERAL SANTA_RUDOLPH_CACHE
target/release/santa --emit-llvm "$tmp/example.ll" --compile "$tmp/example" examples/measurements.santa
grep -q ' = call .*@llvm.ssub.with.overflow.i63' "$tmp/example.ll"
# Execute without the compiler, runtime archive, or source tree on the path.
cd "$tmp"
result=$(SANTA_LLVM=/nonexistent PATH=/nonexistent ./example)
test "$result" = "Part 1: 70
Part 2: 12"
SANTA_LLVM=/nonexistent PATH=/nonexistent ./example -t
