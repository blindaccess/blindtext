#!/usr/bin/env bash
set -euo pipefail

# Move the Writer caret between cells with Tab and Shift+Tab, before going through the table.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
sed '/^    with_reader(fifo, 0xFFBE)$/i\    note(file_item, "cell-next")\n    transmit_message(fifo, "tecla FF09")\n    wait_until_ready(1200)\n    note(file_item, "cell-back")\n    combination(fifo, 0xFFE1, TABULATOR)\n    wait_until_ready(1200)' "$root/scripts/acceptance/writer-tables/test-writer-merged.sh" >"$output/merged.sh"
grep -q cell-back "$output/merged.sh"
bash "$output/merged.sh" "$root" "$output" "$3"
python3 -I "$root/scripts/acceptance/lib/judge.py" writer-tab "$output/merged.speech" "$output/merged"
