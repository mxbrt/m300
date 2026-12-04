#!/bin/sh
# Checks an installed driver on a real system: creates a queue, prints a
# document through the system's CUPS, and compares what would have gone to
# the laser with what `m300 render` predicts. The queue sends to a local
# network listener instead of the laser.
#
#   sudo packaging/test-install.sh
#
# Needs the driver installed, CUPS running, and `nc`. Used by CI on macOS
# and inside Linux containers; it changes the system's printers, so do not
# run it on a machine whose M300test queue or port 9100 you care about.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
document=$here/tests/fixtures/corpus/windows-test.quartz.pdf
work=$(mktemp -d)
queue=M300test
port=9100
trap 'lpadmin -x $queue 2>/dev/null || true; kill $listener 2>/dev/null || true; rm -rf "$work"' EXIT

fail() {
    echo "FAILED: $*" >&2
    echo "--- CUPS error log ---" >&2
    tail -40 /var/log/cups/error_log >&2 2>/dev/null || true
    exit 1
}

echo "== installed version: $(m300 --version)"
m300 profiles list | grep -q '(default)' || fail "no default profile"

echo "== devices CUPS offers"
if lpinfo -v 2>/dev/null | grep m300usb; then
    echo "the m300usb backend is installed and found"
else
    echo "NOTE: the m300usb backend is not offered by CUPS on this system"
fi

echo "== creating the queue"
nc -l $port > "$work/sent.m300" &
listener=$!
m300 setup --queue $queue --device "socket://127.0.0.1:$port" || fail "m300 setup"
lpoptions -p $queue -l | grep -q 'Profile/Material profile' || fail "the queue does not offer the profiles"

echo "== printing"
lp -d $queue -t windows-test.quartz.pdf -o Profile=cork "$document" || fail "lp"
tries=0
while [ -n "$(lpstat -W not-completed -o $queue 2>/dev/null)" ]; do
    tries=$((tries + 1))
    [ $tries -lt 120 ] || fail "the job did not finish: $(lpstat -p $queue 2>&1)"
    sleep 0.5
done
wait $listener 2>/dev/null || true

echo "== comparing with the prediction"
m300 render "$document" --profile cork --job "$work/expected.m300" > "$work/report.txt" || fail "m300 render"
cat "$work/report.txt"
[ -s "$work/sent.m300" ] || fail "nothing was sent: $(lpstat -p $queue 2>&1)"
cmp "$work/sent.m300" "$work/expected.m300" || fail "the job that was sent differs from the prediction"
m300 decode "$work/sent.m300" | tail -1 | grep -q end_job || fail "the job is incomplete"

echo "OK: a print through the system's CUPS produced the expected laser job ($(wc -c < "$work/sent.m300" | tr -d ' ') bytes)"
