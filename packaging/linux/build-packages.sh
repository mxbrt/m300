#!/bin/sh
# Builds the .deb and .rpm packages from a built binary.
#
#   packaging/linux/build-packages.sh path/to/m300 amd64|arm64 [output-directory]
#
# Needs nfpm (https://nfpm.goreleaser.com).
set -eu
cd "$(dirname "$0")/../.."
BINARY=$1
ARCH=$2
out=${3:-dist}
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export BINARY ARCH VERSION
mkdir -p "$out"
for format in deb rpm; do
    nfpm package --config packaging/linux/nfpm.yaml --packager $format --target "$out/"
done
ls -l "$out"
