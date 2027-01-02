#!/usr/bin/env bash
# Cleans blindtext's build temporaries: runs cargo clean, checks that `target` takes no space, and
# warns about Rust processes still running (does not kill them).
#
# Exit codes: 0 all good, 1 a step failed, 2 incorrect usage.
set -uo pipefail

root=$(cd "$(dirname "$0")/.." && pwd) || exit 2
cd "$root" || exit 2
# shellcheck source=lib/output_result.sh
source "$root/scripts/lib/output_result.sh"

usage_text="usage: scripts/clean_up.sh [--detalle] [--json]
  --detalle  show the whole output of each tool
  --json     print a JSON object with the steps and the result
exit codes: 0 all good, 1 something failed, 2 wrong usage"
output_start "$usage_text" "$@"

# Checks that target does not exist or weighs 0B.
# shellcheck disable=SC2329 # output_step calls it
check_target() {
  if [ ! -e target ]; then
    echo "target does not exist"
    return 0
  fi
  local extent
  extent=$(du -sh target | cut -f1)
  echo "target takes $extent"
  case "$extent" in
    0B | 0) return 0 ;;
    *) return 1 ;;
  esac
}

# Rust processes still alive: pid and name, one per line.
processes_of_rust() {
  ps -A -o pid= -o comm= | awk '
    { n = split($2, parts, "/"); name = parts[n] }
    name == "cargo" || name == "rustc" || name == "rust-analyzer" { print $1 " " name }
  '
}

output_begin 3

output_step "cargo clean" "see in the detail why cargo could not delete target" cargo clean
output_step "empty target" "delete the target folder by hand, or close what uses it, and run again" \
  check_target

output_start_step "rust processes"
if ! processes=$(processes_of_rust); then
  output_end_step "rust processes" fallo "the processes could not be listed" ""
  output_final
  exit
fi
if [ -n "$processes" ]; then
  while read -r pid object_name; do
    output_notice "$object_name is still running with pid $pid. It was not stopped: close it if nobody needs it"
  done <<EOF
$processes
EOF
fi
output_end_step "rust processes" ok "" ""

output_final
outcome=$?
exit "$outcome"
