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
# The reader is chosen with the lock, after the tree is known to be the one that was asked for.
if [ "$1" = --verify ]; then
    BLINDTEXT_PREVIOUS_READER=${BLINDTEXT_PREVIOUS_READER:-$(published_reader 2>/dev/null)}
    export BLINDTEXT_PREVIOUS_READER
    echo "The speed is compared with: ${BLINDTEXT_PREVIOUS_READER:-nothing, the package of this version is missing}"
    exec scripts/verify_project.sh
fi
BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$1/evidence.json flock -o ~/verificar.cerrojo \
    bash "$1/run-tree.sh" "$2" bash "$1/gate.sh" --verify >"$1/gate.log" 2>&1
echo "exit $?" >>"$1/gate.log"
