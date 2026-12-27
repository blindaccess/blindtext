#!/bin/bash
# In the VM: keep exactly the files of ~/tree-files.txt and commit them. The others go to ~/extra-files.
cd ~/blindtext-claude || exit 1
export BLINDTEXT_SIN_PUSH=1
git -c core.quotepath=false ls-files -co --exclude-standard | sort >~/vm-files.txt
sort ~/tree-files.txt | comm -23 ~/vm-files.txt - | while IFS= read -r file; do
    [ -e "$file" ] || continue
    echo "extra: $file"
    mkdir -p ~/extra-files/"$(dirname "$file")"
    mv -n "$file" ~/extra-files/"$file"
done
git add -A
git diff --cached --quiet || git -c user.name=blindtext -c user.email=blindtext@localhost commit -q -m "árbol de la rama claude"
git rev-parse 'HEAD^{tree}'
