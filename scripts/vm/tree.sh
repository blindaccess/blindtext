#!/bin/bash
# In the VM: take the tree that comes by the input and commit it: tree.sh FOLDER TREE
# It ends well only with that tree committed and clean. FOLDER has the list of its files, in tree-files.txt. The other files of the tree go to ~/extra-files.
folder=$1
expected=$2
set -o pipefail
cd ~/blindtext-claude || exit 1
export BLINDTEXT_SIN_PUSH=1
# what somebody left there without saving is not written over
changes=$(git status --porcelain) && [ -z "$changes" ] ||
    { echo "The tree of the machine has changes that are not saved."; exit 1; }
tar xf - || exit 1
# without a whole list every file of the tree would be moved away
[ -s "$folder/tree-files.txt" ] || { echo "The list of files is empty."; exit 1; }
git -c core.quotepath=false ls-files -co --exclude-standard | sort >"$folder/vm-files.txt" || exit 1
sort "$folder/tree-files.txt" | comm -23 "$folder/vm-files.txt" - | while IFS= read -r file; do
    [ -e "$file" ] || continue
    echo "extra: $file"
    mkdir -p ~/extra-files/"$(dirname "$file")" && mv -n "$file" ~/extra-files/"$file" || exit 1
done || exit 1
# git keeps no empty folder, and Cargo takes one in crates for a package without its manifest
[ ! -d crates ] || find crates -mindepth 1 -type d -empty -delete || exit 1
git add -A || exit 1
[ "$(git write-tree)" = "$expected" ] || { echo "The index does not have the expected tree."; exit 1; }
git diff --cached --quiet || git -c user.name=blindtext -c user.email=blindtext@localhost commit -q -m "árbol de la rama claude" || exit 1
changes=$(git status --porcelain) && [ -z "$changes" ] || { echo "The tree is not clean."; exit 1; }
git rev-parse 'HEAD^{tree}'
