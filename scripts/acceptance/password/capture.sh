#!/usr/bin/env bash
set -euo pipefail

# Use only the synthetic entries in the existing GTK fixture.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
case "$3" in
    insert|caps) ;;
    *) exit 2 ;;
esac

# Exit through the selected reader shortcut after returning to plain text.
fixture="$root/scripts/acceptance/gtk-password/run-gtk-password-echo.sh"
sed "s/--modo pasos/--tecla-lector $3 --modo pasos/; /wait_until_ready(1200)/a\\    with_reader(fifo, KEY_Q)\n    wait_until_ready(500)" "$fixture" >"$output/fixture.sh"
# Suppress the fixture's opt-in log for the normal reader check.
if [[ ${BLINDTEXT_PRIVATE_TEST:-} == 1 ]]; then
    sed -i '/^export BLINDTEXT_REGISTRAR_DICHOS=/d' "$output/fixture.sh"
fi
bash "$output/fixture.sh" "$root" "$output"
grep -Fxq 0 "$output/password.estado"
