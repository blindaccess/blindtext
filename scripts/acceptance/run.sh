#!/bin/bash
# Run the checks with real programs, two at a time, and keep what the reader says in each one.
# Usage, in a Linux machine: run.sh READER_BINARY NEW_OUTPUT_FOLDER [PATTERN]
# PATTERN is a regular expression for the names of checks.txt. With more than two at once the computer
# falls behind and the results are not reliable.
set -uo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE
newline=$'\n'
[ "$#" -ge 2 ] || { sed -n '3,5p' "$0"; exit 2; }
here=$(cd -- "$(dirname -- "$0")" && pwd) || exit 1
repository=$(cd -- "$here/../.." && pwd) || exit 1
READER=$(realpath -- "$1") && [ -x "$READER" ] || { echo "The reader is not there: $1"; exit 2; }
case $2 in *"$newline"*) echo "The folder has a newline in its name."; exit 2 ;; esac
selected=$(grep -E "^[^|]*(${3:-})[^|]*\\|" "$here/checks.txt") || { echo "No check has that name."; exit 2; }
mkdir -- "$2" && output=$(cd -- "$2" && pwd) || exit 1
export READER here repository output

# Run one check. The ones of the folder `reader` make their own output folder.
one() {
    IFS='|' read -r name script arguments <<<"$1"
    folder=$output/$name; start=$SECONDS
    case $script in reader/*) ;; *) mkdir -- "$folder" || return 1 ;; esac
    eval "set -- ${arguments//@READER@/\"\$READER\"}"
    timeout -k 5 240 bash "$here/$script" "$repository" "$folder" "$@" >"$folder.log" 2>&1 </dev/null
    status=$?
    find "$folder" \( -name '*.speech' -o -name '*.dichos' \) -type f -print0 | sort -z |
        xargs -0 -r cat | cut -f2- >"$folder.txt" || status=98
    echo "$name exit $status phrases $(grep -c . "$folder.txt") seconds $((SECONDS - start))" |
        tee -a "$output/results.txt"
}
export -f one
xargs -d '\n' -P 2 -I{} bash -c 'one "$1"' _ {} <<<"$selected"
# a check without its line did not end
[ "$(wc -l <"$output/results.txt")" -eq "$(wc -l <<<"$selected")" ] || { echo "Some check did not end."; exit 1; }
! grep -qv ' exit 0 ' "$output/results.txt"
