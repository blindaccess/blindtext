#!/bin/bash
# In the VM: take the tree that comes by the input and commit it: tree.sh FOLDER TREE
# It ends well only with that tree committed and clean. Until the whole tree is there and is the expected one,
# nothing changes in the repository, so a copy that fails can be tried again.
folder=$1
expected=$2
set -o pipefail
cd ~/blindtext-claude || exit 1
# what somebody left there without saving is not written over
changes=$(git status --porcelain) && [ -z "$changes" ] ||
    { echo "The tree of the machine has changes that are not saved."; exit 1; }
incoming=$(mktemp -d "$folder/tree.XXXXXX") || exit 1
trap 'rm -rf -- "$incoming"' EXIT
mkdir "$incoming/files" && tar xf - -C "$incoming/files" || exit 1
# The repository gets the files, with an index that is only of this copy
own_index() { GIT_INDEX_FILE=$incoming/index git --work-tree="$incoming/files" "$@"; }
own_index add -A -f || exit 1
[ "$(own_index write-tree)" = "$expected" ] || { echo "The files are not the ones of the expected tree."; exit 1; }
# git only writes the files that change, and deletes the ones that are not in the new tree, which stay in its history
if [ "$(git rev-parse 'HEAD^{tree}')" != "$expected" ]; then
    commit=$(git -c user.name=blindtext -c user.email=blindtext@localhost commit-tree "$expected" -p HEAD \
        -m "tree of the claude branch") && git merge -q --ff-only --no-overwrite-ignore "$commit" || exit 1
fi
# git keeps no empty folder, and Cargo takes one in crates for a package without its manifest
[ ! -d crates ] || find crates -mindepth 1 -type d -empty -delete || exit 1
changes=$(git status --porcelain) && [ -z "$changes" ] || { echo "The tree is not clean."; exit 1; }
git rev-parse 'HEAD^{tree}'
