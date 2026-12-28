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

usage_text="uso: scripts/clean_up.sh [--detalle] [--json]
  --detalle  muestra toda la salida de cada herramienta
  --json     imprime un objeto json con los pasos y el resultado
códigos de salida: 0 todo bien, 1 algo falló, 2 uso incorrecto"
output_start "$usage_text" "$@"

# Checks that target does not exist or weighs 0B.
# shellcheck disable=SC2329 # output_step calls it
check_target() {
  if [ ! -e target ]; then
    echo "target no existe"
    return 0
  fi
  local extent
  extent=$(du -sh target | cut -f1)
  echo "target ocupa $extent"
  case "$extent" in
    0B | 0) return 0 ;;
    *) return 1 ;;
  esac
}

# Rust processes still alive: pid and name, one per line.
processes_of_rust() {
  ps -A -o pid= -o comm= | awk '
    { n = split($2, partes, "/"); nombre = partes[n] }
    nombre == "cargo" || nombre == "rustc" || nombre == "rust-analyzer" { print $1 " " nombre }
  '
}

output_begin 3

output_step "cargo clean" "mirá en el detalle por qué cargo no pudo borrar target" cargo clean
output_step "target vacío" "borrá la carpeta target a mano o cerrá lo que la usa y volvé a correr" \
  check_target

output_start_step "procesos de rust"
processes=$(processes_of_rust)
if [ -n "$processes" ]; then
  while read -r pid object_name; do
    output_notice "sigue corriendo $object_name con pid $pid. no se detuvo, cerralo vos si ya no hace falta"
  done <<EOF
$processes
EOF
fi
output_end_step "procesos de rust" ok "" ""

output_final
outcome=$?
exit "$outcome"
