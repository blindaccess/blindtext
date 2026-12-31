#!/bin/bash
# Check the committed tree in the Linux VM: vm.sh copy, vm.sh tests, or vm.sh gate EVIDENCE.json
set -o pipefail
target=${BLINDTEXT_VM:?set BLINDTEXT_VM to user@host of the Linux test machine}
tools=$(cd "$(dirname "$0")" && pwd) || exit 1
cd "$(git -C "$tools" rev-parse --show-toplevel)" || exit 1
work=$(mktemp -d) || exit 1

vm() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$target" "$@"; }

# Leave the same tree in the VM. Anything that is not in it goes to ~/extra-files.
copy() {
    changes=$(git status --porcelain) && [ -z "$changes" ] || { echo "The tree is not clean."; return 1; }
    tree=$(git rev-parse 'HEAD^{tree}') || return 1
    # each run has its own folder there, with its lists and its helpers
    folder=$(vm 'mkdir -p ~/vm-runs && mktemp -d ~/vm-runs/run.XXXXXX') && [ -n "$folder" ] || return 1
    git -c core.quotepath=false ls-files >"$work/tree-files.txt" || return 1
    scp -q -o BatchMode=yes "$work/tree-files.txt" "$tools/tree.sh" "$tools/run-tree.sh" "$tools/gate.sh" \
        "$target:$folder/" || return 1
    git ls-files -z | COPYFILE_DISABLE=1 tar --no-xattrs --null -T - -cf - 2>/dev/null |
        vm "flock ~/verificar.cerrojo bash $folder/tree.sh $folder $tree" >"$work/tree.log" ||
        { cat "$work/tree.log"; echo "The copy failed."; return 1; }
    [ "$(tail -1 "$work/tree.log")" = "$tree" ] || { cat "$work/tree.log"; echo "The trees differ."; return 1; }
    echo "The VM has this tree."
}

# Run the Linux tests of the crates that the audit touches.
tests() {
    copy || return 1
    vm "flock -o ~/verificar.cerrojo bash $folder/run-tree.sh $tree nice cargo test -q --locked --no-fail-fast --workspace" \
        >"$work/tests.log" 2>&1
    status=$?
    grep -vE "unused_dependencies|^$|^running" "$work/tests.log"
    echo "end of tests"
    return "$status"
}

# Leave the evidence in its place only when it is whole, and never on top of another file.
bring_evidence() {
    part=$(mktemp "$1.XXXXXX") || return 1
    scp -q -o BatchMode=yes "$target:$folder/evidence.json" "$part" && ln -- "$part" "$1"
    brought=$?
    rm -f -- "$part"
    [ "$brought" -eq 0 ] || echo "The evidence could not be brought."
    return "$brought"
}

# Run the whole gate, which goes on if this connection ends, and bring its evidence.
# Its log and its evidence are in the folder of this run, which no other run shares.
gate() {
    [ ! -e "$1" ] && [ ! -L "$1" ] || { echo "There is already something in $1."; return 1; }
    copy || return 1
    vm "setsid nohup bash $folder/gate.sh $folder $tree >/dev/null 2>&1 </dev/null &" || return 1
    for _ in $(seq 120); do
        sleep 30
        last=$(vm "tail -1 $folder/gate.log" 2>/dev/null)
        case $last in
            "exit 0") bring_evidence "$1" && echo "The gate passed: $1"; return ;;
            "exit "*) vm "tail -40 $folder/gate.log"; echo "The gate failed."; return 1 ;;
        esac
    done
    echo "The gate did not finish in an hour."; return 1
}

case $1 in
    copy | tests) "$1" ;;
    gate) [ -n "$2" ] && gate "$2" ;;
    *) sed -n 2p "$0"; exit 2 ;;
esac
