#!/bin/bash
# In the VM: run the whole gate and leave in the folder of the run its evidence, its log and its
# exit code: gate.sh FOLDER TREE
# The speed is compared with the last package of this machine, which is the previous version.
previous=$(find ~/paquetes -maxdepth 2 -path '*/blindtext-[0-9]*/blindtext' -type f | sort -V | tail -1)
BLINDTEXT_PREVIOUS_READER=${BLINDTEXT_PREVIOUS_READER:-$previous} \
    BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$1/evidence.json flock -o ~/verificar.cerrojo \
    bash "$1/run-tree.sh" "$2" scripts/verify_project.sh >"$1/gate.log" 2>&1
echo "exit $?" >>"$1/gate.log"
