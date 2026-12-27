#!/bin/bash
# Run the checks with real programs, two at a time, and keep what the reader says in each one.
# Usage, in a Linux machine: run.sh READER_BINARY NEW_OUTPUT_FOLDER [PATTERN]
# PATTERN is a regular expression for the names of checks.txt. With more than two at once the computer
# falls behind and the results are not reliable.
set -u
[ "$#" -ge 2 ] || { sed -n '3,5p' "$0"; exit 2; }
here=$(cd -- "$(dirname -- "$0")" && pwd) || exit 1
repository=$(cd -- "$here/../.." && pwd) || exit 1
READER=$(realpath -- "$1") && [ -x "$READER" ] || { echo "The reader is not there: $1"; exit 2; }
mkdir -- "$2" && output=$(cd -- "$2" && pwd) || exit 1
export READER here repository output

# Run one check. The ones of the folder `reader` make their own output folder.
one() {
    IFS='|' read -r name script arguments <<<"$1"
    folder=$output/$name; start=$SECONDS
    case $script in reader/*) ;; *) mkdir -- "$folder" ;; esac
    eval "set -- ${arguments//@READER@/\"\$READER\"}"
    timeout -k 5 240 bash "$here/$script" "$repository" "$folder" "$@" >"$folder.log" 2>&1 </dev/null
    status=$?
    find "$folder" \( -name '*.speech' -o -name '*.dichos' \) -type f -print0 | sort -z |
        xargs -0 -r cat | cut -f2- >"$folder.txt"
    echo "$name exit $status phrases $(grep -c . "$folder.txt") seconds $((SECONDS - start))" |
        tee -a "$output/results.txt"
}
export -f one
grep -E "^[^|]*(${3:-})[^|]*\|" "$here/checks.txt" | xargs -d '\n' -P 2 -I{} bash -c 'one "$1"' _ {}
! grep -qv ' exit 0 ' "$output/results.txt"
