#!/bin/bash
# In the VM: run the whole gate and leave in the folder of the run its evidence, its log and its
# exit code: gate.sh FOLDER TREE
# The speed is compared with the package of the version that the tree still has, because the integration
# changes that version later. No other package takes its place: without it the measurement is pending.
published_reader() {
    local version release reader
    cd ~/blindtext-claude && version=$(cat VERSION) && . project_data/debian/package-platform.sh || return 1
    # shellcheck source=/dev/null
    . /etc/os-release 2>/dev/null
    release=$(package_release) || return 1
    reader=~/paquetes/blindtext-$version-$release-$(uname -m)/blindtext
    [ -f "$reader" ] && echo "$reader"
}
BLINDTEXT_PREVIOUS_READER=${BLINDTEXT_PREVIOUS_READER:-$(published_reader 2>/dev/null)}
export BLINDTEXT_PREVIOUS_READER
echo "The speed is compared with: ${BLINDTEXT_PREVIOUS_READER:-nothing, the package of this version is missing}" >"$1/gate.log"
BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$1/evidence.json flock -o ~/verificar.cerrojo \
    bash "$1/run-tree.sh" "$2" scripts/verify_project.sh >>"$1/gate.log" 2>&1
echo "exit $?" >>"$1/gate.log"
