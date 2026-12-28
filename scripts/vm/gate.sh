#!/bin/bash
# In the VM: run the whole gate and leave its evidence, its log and its exit code: gate.sh FOLDER TREE NAME
BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$HOME/$3.json flock -o ~/verificar.cerrojo \
    bash "$1/run-tree.sh" "$2" scripts/verify_project.sh >~/"$3".log 2>&1
echo "exit $?" >>~/"$3".log
