#!/bin/bash
# In the VM: run a command on one tree, and on no other: run-tree.sh TREE COMMAND [ARGUMENT...]
# Whoever calls it holds the lock, so nobody copies another tree until the command ends.
expected=$1
shift
cd ~/blindtext-claude || exit 1
# shellcheck source=/dev/null
. ~/.cargo/env
is_expected() {
    changes=$(git status --porcelain) && [ -z "$changes" ] && [ "$(git rev-parse 'HEAD^{tree}')" = "$expected" ]
}
is_expected || { echo "The machine has another tree."; exit 1; }
"$@"
status=$?
is_expected || { echo "The tree changed while the command ran."; exit 1; }
exit "$status"
