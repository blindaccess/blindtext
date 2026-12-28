#!/bin/bash
# In the VM: take the tree that comes by the input and commit it: tree.sh FOLDER
# FOLDER has the list of its files, in tree-files.txt. The other files of the tree go to ~/extra-files.
folder=$1
cd ~/blindtext-claude || exit 1
export BLINDTEXT_SIN_PUSH=1
# what somebody left there without saving is not written over
changes=$(git status --porcelain) && [ -z "$changes" ] ||
    { echo "The tree of the machine has changes that are not saved."; exit 1; }
tar xf - || exit 1
git -c core.quotepath=false ls-files -co --exclude-standard | sort >"$folder/vm-files.txt"
sort "$folder/tree-files.txt" | comm -23 "$folder/vm-files.txt" - | while IFS= read -r file; do
    [ -e "$file" ] || continue
    echo "extra: $file"
    mkdir -p ~/extra-files/"$(dirname "$file")"
    mv -n "$file" ~/extra-files/"$file"
done
git add -A
git diff --cached --quiet || git -c user.name=blindtext -c user.email=blindtext@localhost commit -q -m "árbol de la rama claude"
git rev-parse 'HEAD^{tree}'
