#!/bin/sh
# Runs as root after the files are in place.

# The PPD, so the laser appears in the list of models when a printer is added.
mkdir -p /usr/share/ppd/m300
m300 ppd > /usr/share/ppd/m300/m300.ppd || echo "m300: could not write the PPD" >&2

# Refresh an existing queue with the new driver. A new queue is created by
# the user once the adapter is plugged in.
if lpstat -p M300 >/dev/null 2>&1; then
    m300 setup >/dev/null 2>&1 || true
else
    echo "m300: plug in the USB adapter and run: sudo m300 setup"
fi
exit 0
