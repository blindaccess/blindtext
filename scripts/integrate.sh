#!/usr/bin/env bash
# integrates with verification; --reanudar x.yy.zz resumes only the ff of an existing build tag.
# Resuming reuses the previous evidence: it does not verify again or upload another version.
set -uo pipefail
# shellcheck source=lib/workspace_version.sh
. "$(dirname -- "${BASH_SOURCE[0]}")/lib/workspace_version.sh" || exit 2

usage_text() { echo 'usage: scripts/integrate.sh "description (f05.001)" [punto|fase|hito] | --reanudar x.yy.zz'; exit 2; }
resume=""; details=""; value_type=punto
if [ "${1:-}" = --reanudar ]; then
  [ "$#" -eq 2 ] || usage_text
  resume=$2
  [[ "$resume" =~ ^[0-9]+\.[0-9][0-9]\.[0-9][0-9]$ ]] || usage_text
else
  [ "$#" -ge 1 ] && [ "$#" -le 2 ] && [ -n "$1" ] || usage_text
  details=$1; value_type=${2:-punto}
  case "$value_type" in punto|fase|hito) ;; *) usage_text ;; esac
fi
root=$(git rev-parse --show-toplevel) || exit 2
cd "$root" || exit 2
branch=$(git branch --show-current) || exit 2
if [ "$branch" = main ] || [ -z "$branch" ]; then
  echo 'error: integrate from the branch of an agent, not from main'; exit 2
fi
changes=$(git status --porcelain) || { echo 'error: git could not tell the state of the tree'; exit 1; }
if [ -n "$changes" ]; then
  echo 'error: there are changes without a commit. Commit them before integrating'; exit 1
fi
latch="$(git rev-parse --path-format=absolute --git-common-dir)/blindtext-integrando"
if ! mkdir "$latch" 2>/dev/null; then
  echo "error: the other agent is integrating. Try again later. If nobody is integrating, delete $latch"; exit 1
fi
primary=""; base=""; restore=0; compatible=()
finalize() {
  local source_code=$?
  trap - EXIT
  if [ "$restore" -eq 1 ] && [ "${#compatible[@]}" -gt 0 ]; then
    git -C "$primary" reset -q "$base" -- "${compatible[@]}" || {
      echo 'error: the index of the compatible paths could not be restored'; source_code=1;
    }
  fi
  rm -f "$latch/worktrees" "$latch/paths" "$latch/version" "$latch/version-tag" "$latch/manifest"
  rm -rf -- "${latch:?}/tree"
  rmdir "$latch" || source_code=1
  exit "$source_code"
}
trap finalize EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# Tell whether the manifest of a commit is the verified one with this version and nothing else. One without a
# version of the packages stays the same.
only_the_manifest_version() { # VERIFIED COMMIT VERSION_BEFORE PACKAGES
  git show "$1:Cargo.toml" > "$latch/manifest" || return 1
  if [ -n "$3" ]; then
    git show "$1:Cargo.toml" | replace_workspace_version "$4" > "$latch/manifest" || return 1
  fi
  git show "$2:Cargo.toml" | cmp -s - "$latch/manifest"
}

# Print the mode of each file that the version changes.
modes_of_the_version() { # COMMIT
  git ls-tree "$1" -- VERSION Cargo.toml Cargo.lock | awk '{ print $1, $4 }'
}

# Tell whether a commit follows the verified one, only changes versions and says this one. Somebody may write
# after the packages were asked, so the ones of the commit are asked again.
only_the_version() { # VERIFIED COMMIT VERSION PACKAGES
  local changed
  [ "$(git rev-parse "$2^")" = "$1" ] || return 1
  printf '%s\n' "$3" > "$latch/version" && git show "$2:VERSION" > "$latch/version-tag" || return 1
  cmp -s "$latch/version" "$latch/version-tag" || return 1
  changed=$(git diff --name-only "$1" "$2" -- . ':!VERSION' ':!Cargo.toml' ':!Cargo.lock') || return 1
  [ -z "$changed" ] || return 1
  # the modes are of the verified tree too
  [ "$(modes_of_the_version "$1")" = "$(modes_of_the_version "$2")" ] || return 1
  changed=$(git diff -U0 "$1" "$2" -- Cargo.lock) || return 1
  local before
  before=$(git show "$1:Cargo.toml" | read_workspace_version) || return 1
  only_the_manifest_version "$1" "$2" "$before" "$4" || return 1
  changed=$(sed -E '/^[+-]/!d; /^(---|\+\+\+) /d' <<<"$changed" |
    grep -vxF -e "-version = \"$before\"" -e "+version = \"$4\"")
  # nothing left is the good answer, and a search that failed is not one
  [ "$?" -eq 1 ] && [ -z "$changed" ]
}

# Tell whether the lock file of a commit fits its manifests: one that kept its old lines is in no diff.
lock_fits() { # COMMIT
  mkdir "$latch/tree" && git archive "$1" | tar -xf - -C "$latch/tree" &&
    (cd "$latch/tree" && cargo metadata --locked --format-version 1 >/dev/null)
}

advance_main() {
  local ref=$1 data_field candidate="" file_path anticipated current_item assistance
  git worktree list --porcelain -z > "$latch/worktrees" || return 1
  while IFS= read -r -d '' data_field; do
    case "$data_field" in
      'worktree '*) candidate=${data_field#worktree } ;;
      'branch refs/heads/main') primary=$candidate ;;
    esac
  done < "$latch/worktrees"
  [ -n "$primary" ] && [ "$(git -C "$primary" branch --show-current)" = main ] || {
    echo 'error: main has to be open in a worktree'; return 1;
  }
  base=$(git -C "$primary" rev-parse HEAD) || return 1
  git merge-base --is-ancestor "$base" "$ref" || {
    echo "error: main moved on from the base of build $ref and is no longer its ancestor ($base)";
    echo 'error: the evidence of the build is not used again and main does not move; the tag stays';
    echo 'recovery: create a branch from main, take there only the work commits that come before the version commit, and run the normal integration to check and create a new version';
    echo 'references: the current main and the tag of the build are untouched; see git log --graph --decorate before choosing the commits';
    return 3;
  }
  git -C "$primary" diff --cached --quiet -- || { echo 'error: the index of main is not clean'; return 1; }
  git -C "$primary" diff --name-only -z -- > "$latch/paths" || return 1
  while IFS= read -r -d '' file_path; do
    [ -f "$primary/$file_path" ] && [ ! -L "$primary/$file_path" ] || {
      echo "error: a change of main is missing or is not a regular file: $file_path"; return 1;
    }
    [ "$(git cat-file -t "$ref:$file_path" 2>/dev/null)" = blob ] || return 1
    anticipated=$(git rev-parse "$ref:$file_path") || return 1
    current_item=$(git -C "$primary" hash-object --no-filters -- "$file_path") || return 1
    [ "$current_item" = "$anticipated" ] || { echo "error: main has another edit of: $file_path"; return 1; }
    compatible+=("$file_path")
  done < "$latch/paths"
  if [ "${#compatible[@]}" -gt 0 ]; then
    restore=1
    git -C "$primary" add -- "${compatible[@]}" || return 1
    git -C "$primary" diff --cached --quiet "$ref" -- "${compatible[@]}" || {
      echo 'error: the prepared content or modes are not those of the destination'; return 1;
    }
  fi
  assistance=$(git merge -h 2>&1 || true)
  case "$assistance" in
    *overwrite-ignore*) ;;
    *) echo 'error: this git cannot protect ignored files; update git before integrating'; return 1 ;;
  esac
  git -C "$primary" -c merge.autostash=false merge -q --ff-only --no-overwrite-ignore "$ref" || return 1
  restore=0
}

if [ -n "$resume" ]; then
  version=$resume
  accessible_label="refs/tags/v$version"
  [ "$(git cat-file -t "$accessible_label" 2>/dev/null)" = tag ] || { echo 'error: the annotated tag is missing'; exit 1; }
  [ "$(git for-each-ref --format='%(contents)' "$accessible_label")" = "build $version" ] || {
    echo 'error: the tag is not of a build of this script'; exit 1;
  }
  destination=$(git rev-parse "$accessible_label^{commit}") || exit 1
  printf '%s\n' "$version" > "$latch/version"
  git show "$destination:VERSION" > "$latch/version-tag" || exit 1
  cmp -s "$latch/version" "$latch/version-tag" || { echo 'error: VERSION is not that of the tag'; exit 1; }
  git merge-base --is-ancestor "$destination" HEAD || { echo 'error: the build is not an ancestor of the branch of the agent'; exit 1; }
else
  if ! git rebase main >/dev/null 2>&1; then
    git rebase --abort
    echo 'error: there are conflicts with main. Run git rebase main, solve them and try again'; exit 1
  fi
  verified=$(git rev-parse HEAD) || exit 1
  scripts/verify_project.sh || { echo 'error: the check failed. Nothing was integrated'; exit 1; }
  # What somebody left meanwhile was not verified, and it stays as it is.
  changes=$(git status --porcelain) || { echo 'error: git could not tell the state of the tree'; exit 1; }
  [ "$(git rev-parse HEAD)" = "$verified" ] && [ -z "$changes" ] || {
    echo 'error: the tree changed during the check. Nothing was integrated'; exit 1;
  }
  scripts/version.sh "$value_type" >/dev/null || exit 1
  version=$(cat VERSION)
  cargo check --workspace --quiet || exit 1
  # Every package says the version that the tag is going to say.
  expected=$(awk -F. '{ printf "%d.%d.%d", $1, $2, $3 }' VERSION)
  packaged=$(cargo metadata --no-deps --format-version 1 | python3 -c '
import json, sys
print(" ".join(sorted({package["version"] for package in json.load(sys.stdin)["packages"]})))') || exit 1
  [ "$packaged" = "$expected" ] || {
    echo "error: the packages say $packaged and the version is $expected"; exit 1;
  }
  message_body=""
  # The version is signed as the last commit of the branch.
  coauthor=$(git log -1 --format='%(trailers:key=Co-Authored-By,valueonly)' "$branch" | sed -n 1p)
  if [ -n "$coauthor" ]; then message_body=$'\n\n'"Co-Authored-By: $coauthor"; fi
  git commit -q -m "$version: $details$message_body" -- VERSION Cargo.toml Cargo.lock || exit 1
  # Somebody may commit at any moment, so from here on the commit has its own name.
  released=$(git rev-parse HEAD) || exit 1
  only_the_version "$verified" "$released" "$version" "$expected" || {
    echo "error: the version commit has other changes, so it got no tag. To undo it: git reset --soft $verified"
    exit 1
  }
  lock_fits "$released" || {
    echo "error: Cargo.lock is not of the version, so the commit got no tag. To undo it: git reset --soft $verified"
    exit 1
  }
  git tag -a "v$version" -m "build $version" "$released" || exit 1
  destination=$(git rev-parse "refs/tags/v$version^{commit}") || exit 1
fi
advance_main "$destination"
code_progress=$?
if [ "$code_progress" -ne 0 ]; then
  if [ "$code_progress" -eq 3 ]; then
    echo 'error: build the integration again from main, as in docs/contributing/recover-integration.md';
  else
    echo "error: main could not move forward; resume with scripts/integrate.sh --reanudar $version";
  fi
  exit 1;
fi
echo "done: integrated version $version"
