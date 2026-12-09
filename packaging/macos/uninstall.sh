#!/bin/sh
# Removes the M-300 driver. Run as: sudo /Library/Printers/M300/uninstall.sh
# The profiles file in /Library/Application Support/m300 is kept.
set -u
if [ "$(id -u)" -ne 0 ]; then
    echo "run this with sudo" >&2
    exit 1
fi
lpadmin -x M300 2>/dev/null
# Left behind by version 0.1.0-rc.1, which had a USB backend of its own.
rm -f /usr/libexec/cups/backend/m300usb
rm -f /usr/local/bin/m300
rm -f "/Library/Printers/PPDs/Contents/Resources/ULS M-300.ppd"
rm -rf /Library/Printers/M300
pkgutil --forget io.github.mxbrt.m300 >/dev/null 2>&1
echo "the M-300 driver was removed"
