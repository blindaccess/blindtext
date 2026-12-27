#!/bin/bash
# Run the check of inserted alerts in both browsers, one after the other, in the VM.
# Usage: alerts-both.sh <new output folder> [insert|caps]
# It needs the debug build of the reader: cargo build --locked
repository=$(cd "$(dirname "$0")/../../.." && pwd) || exit 1
[ -n "${1:-}" ] || { echo "missing: a new output folder" >&2; exit 2; }
out=$1; profile=${2:-insert}
mkdir -p "$out/firefox" "$out/chromium" || exit 1
out=$(cd "$out" && pwd)
check=$repository/scripts/acceptance/alerts/check-alerts.sh
result=0

# Keep going after a failure, so both browsers are always tried.
for browser in firefox chromium; do
    timeout 170 bash "$check" "$repository" "$out/$browser" "$profile" "$browser" >"$out/$browser.txt" 2>&1
    status=$?
    [ "$status" -eq 0 ] || result=1
    echo "== $browser: exit $status"
    cat "$out/$browser.txt"
done
exit "$result"
