#!/bin/bash
# In the VM: run the whole gate and leave its evidence, its log and its exit code: gate.sh NAME
cd ~/blindtext-claude || exit 1
. ~/.cargo/env
BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$HOME/$1.json flock -o ~/verificar.cerrojo scripts/verify_project.sh >~/"$1".log 2>&1
echo "exit $?" >>~/"$1".log
