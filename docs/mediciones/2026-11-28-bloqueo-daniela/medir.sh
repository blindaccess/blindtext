#!/usr/bin/env bash
# Run on Debian as the test user, giving the probe binary's path.
set -euo pipefail
test "$#" -eq 1
sonda=$1
: "${BLINDTEXT_ORT:?}" "${BLINDTEXT_VOZ:?}"
usuario_id=$(id -u)
grupo_id=$(id -g)
test "$usuario_id" -ne 0

limitar() {
    local limite=$1 caso=$2
    sudo -n -- /usr/bin/prlimit --memlock="$limite:$limite" -- /usr/bin/setpriv \
        --reuid="$usuario_id" --regid="$grupo_id" --init-groups \
        --inh-caps=-all --ambient-caps=-all --bounding-set=-all --no-new-privs -- \
        /usr/bin/env HOME="$HOME" BLINDTEXT_ORT="$BLINDTEXT_ORT" BLINDTEXT_VOZ="$BLINDTEXT_VOZ" \
        "$sonda" "$caso"
}

prlimit --memlock
"$sonda" normal
/usr/bin/prlimit --memlock=8388608:8388608 -- "$sonda" rechazo-8-MiB
limitar 67108864 rechazo-64-MiB
limitar 134217728 bloqueada
