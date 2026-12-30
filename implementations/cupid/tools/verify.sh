#!/usr/bin/env bash
# Run the process-per-case release checks. Avoid overwriting recorded results.
set -euo pipefail
cd "$(dirname "$0")/.."
spec=${1:-../..}
out=${2:-_build/verification}
mkdir -p "$out"
suite=$spec/conformance/run.py
rev=$(git rev-parse HEAD 2>/dev/null || echo "local source")
limits='memory budget of 4 GiB or less (SANTA_CUPID_MEMORY), 64 MiB stack for nested syntax and non-tail calls, 2^28-bit products and shifts, native collection sizes. Regex max depth 1024, 10000000 repeat transitions per search. curl timeout 30s per hop.'
common=(--jobs "${JOBS:-4}" --timeout 40 --implementation-revision "$rev" --limits "$limits" --library-mode optimized)
cmp stdlib/standard.santa "$spec/stdlib/standard.santa"
make check
python3 "$suite" "${common[@]}" --profile core --core-api --match '^coreapi[.]' --report "$out/core-api.json" -- ./santa-core
unshare --user --map-root-user --net bash -c 'ip link set lo up && exec "$@"' _ \
  python3 "$suite" "${common[@]}" --profile cli --mock-aoc --match '^transport[.]' --report "$out/transport.json" -- ./santa-mock
python3 "$suite" "${common[@]}" --profile cli --report "$out/cli.json" -- ./santa
