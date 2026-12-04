#!/bin/sh
# Runs as root before the files are removed. On an upgrade the queue stays:
# Debian passes "upgrade", RPM passes 1.
case "${1:-}" in
    upgrade | 1) exit 0 ;;
esac
lpadmin -x M300 2>/dev/null || true
rm -rf /usr/share/ppd/m300
exit 0
