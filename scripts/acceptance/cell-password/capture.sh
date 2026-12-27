#!/usr/bin/env bash
set -euo pipefail

# Move the Writer caret between cells with Tab and Shift+Tab.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
sed '/request.touch()/c\    transmit_message(fifo, "tecla FF09")\n    wait_until_ready(1200)\n    combination(fifo, 0xFFE1, TABULATOR)\n    wait_until_ready(1200)
' "$root/scripts/acceptance/writer-tables/test-writer-merged.sh" >"$output/merged.sh"
bash "$output/merged.sh" "$root" "$output" "$3"
