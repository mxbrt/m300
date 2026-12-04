#!/bin/sh
# Runs inside a clean Debian, Ubuntu or Fedora container with the source
# tree as the working directory and the packages in dist/: installs the
# driver, prints through CUPS, uninstalls.
set -eu

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -y -q netcat-openbsd ./dist/*_amd64.deb
    remove() { apt-get remove -y -q m300; }
else
    dnf install -y -q nmap-ncat ./dist/*.x86_64.rpm
    remove() { dnf remove -y -q m300; }
fi

test -x /usr/lib/cups/filter/pdftom300
test "$(stat -c %a /usr/lib/cups/backend/m300usb)" = 700
test -s /usr/share/ppd/m300/m300.ppd

# Containers have no service manager; start the scheduler by hand.
/usr/sbin/cupsd
tries=0
until lpstat -r 2>/dev/null | grep -q "is running"; do
    tries=$((tries + 1))
    [ $tries -lt 40 ] || { echo "cupsd did not start"; exit 1; }
    sleep 0.5
done

sh packaging/test-install.sh

remove
test ! -e /usr/bin/m300
test ! -e /usr/lib/cups/filter/pdftom300
test ! -e /usr/share/ppd/m300
echo "OK: installed, printed and removed"
