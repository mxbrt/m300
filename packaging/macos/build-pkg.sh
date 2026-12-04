#!/bin/sh
# Builds the macOS installer package.
#
#   packaging/macos/build-pkg.sh [output-directory]
#
# Run on macOS with the system toolchain (Xcode command line tools and
# rustup), not inside the Nix shell: the filter must link only system
# libraries, or the CUPS sandbox refuses to start it.
set -eu

cd "$(dirname "$0")/../.."
out=${1:-dist}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# A universal binary, so one package serves Apple silicon and Intel Macs.
# M300_TARGETS narrows this for a quick local build.
binaries=""
for target in ${M300_TARGETS:-aarch64-apple-darwin x86_64-apple-darwin}; do
    cargo build --release --locked -p m300-cups --target "$target"
    binaries="$binaries target/$target/release/m300"
done
# shellcheck disable=SC2086
lipo -create -output "$work/m300" $binaries

if otool -L "$work/m300" | grep -q /nix/store; then
    echo "error: the binary links libraries from /nix/store; build outside the Nix shell" >&2
    exit 1
fi

# The program is installed three times, once per role; its file name
# selects the role.
root=$work/root
install -d "$root/Library/Printers/M300"
for name in m300 pdftom300 m300usb; do
    install -m 755 "$work/m300" "$root/Library/Printers/M300/$name"
done
install -m 755 packaging/macos/uninstall.sh "$root/Library/Printers/M300/uninstall.sh"
install -m 644 LICENSE "$root/Library/Printers/M300/LICENSE"
install -m 644 third_party/hayro/LICENSE-MIT "$root/Library/Printers/M300/LICENSE-hayro"

mkdir -p "$out"
pkgbuild \
    --root "$root" \
    --scripts packaging/macos/scripts \
    --identifier io.github.mxbrt.m300 \
    --version "$version" \
    --ownership recommended \
    "$out/m300-$version-macos.pkg"
echo "$out/m300-$version-macos.pkg"
