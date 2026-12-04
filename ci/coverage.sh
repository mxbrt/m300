#!/bin/sh
# Measures test coverage and writes an HTML report plus a badge.
#
#   ci/coverage.sh [output-directory]
#
# Needs cargo-llvm-cov. third_party/ is upstream code and is left out.
set -eu
cd "$(dirname "$0")/.."
out=${1:-site/coverage}
mkdir -p "$out"
ignore='third_party/|/tests/|/examples/'

cargo llvm-cov --workspace --locked --no-report
cargo llvm-cov report --ignore-filename-regex "$ignore" --html --output-dir "$out/report"
cargo llvm-cov report --ignore-filename-regex "$ignore" --summary-only | tee "$out/summary.txt"
percent=$(cargo llvm-cov report --ignore-filename-regex "$ignore" --json --summary-only |
    sed -n 's/.*"lines":{[^}]*"percent":\([0-9.]*\).*/\1/p' | head -1)
percent=$(printf '%.0f' "$percent")

if [ "$percent" -ge 90 ]; then colour=brightgreen
elif [ "$percent" -ge 75 ]; then colour=yellowgreen
elif [ "$percent" -ge 60 ]; then colour=yellow
else colour=red; fi
# Read by shields.io: https://img.shields.io/endpoint?url=.../coverage/badge.json
printf '{"schemaVersion":1,"label":"coverage","message":"%s%%","color":"%s"}\n' "$percent" "$colour" > "$out/badge.json"
mv "$out/report/html"/* "$out/" 2>/dev/null || true
rm -rf "$out/report"
echo "line coverage: $percent %"
