#!/bin/sh
# Builds the documentation site: the user guide at the top, the API
# reference under api/.
#
#   ci/docs.sh [output-directory]
#
# Needs mdbook and cargo.
set -eu
cd "$(dirname "$0")/.."
out=${1:-site}
mkdir -p "$out"
mdbook build --dest-dir "$(cd "$out" && pwd)"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude m300-hayro --no-deps --locked
rm -rf "$out/api"
cp -R target/doc "$out/api"
# The API reference has no page of its own at its root.
printf '<meta http-equiv="refresh" content="0; url=m300_core/index.html">\n' > "$out/api/index.html"
