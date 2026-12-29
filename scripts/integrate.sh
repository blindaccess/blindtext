#!/usr/bin/env bash
# integrates with verification; --reanudar x.yy.zz resumes only the ff of an existing build tag.
# Resuming reuses the previous evidence: it does not verify again or upload another version.
set -uo pipefail

usage_text() { echo 'uso: scripts/integrate.sh "descripción (f05.001)" [punto|fase|hito] | --reanudar x.yy.zz'; exit 2; }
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
  echo 'error: se integra desde la rama de un agente, no desde main'; exit 2
fi
if [ -n "$(git status --porcelain)" ]; then
  echo 'error: hay cambios sin commitear. commiteá antes de integrar'; exit 1
fi
latch="$(git rev-parse --path-format=absolute --git-common-dir)/blindtext-integrando"
if ! mkdir "$latch" 2>/dev/null; then
  echo "error: el otro agente está integrando. reintentá más tarde. si nadie integra, borrá $latch"; exit 1
fi
primary=""; base=""; restore=0; compatible=()
finalize() {
  local source_code=$?
  trap - EXIT
  if [ "$restore" -eq 1 ] && [ "${#compatible[@]}" -gt 0 ]; then
    git -C "$primary" reset -q "$base" -- "${compatible[@]}" || {
      echo 'error: no se pudo restaurar el index de los caminos compatibles'; source_code=1;
    }
  fi
  rm -f "$latch/worktrees" "$latch/rutas" "$latch/version" "$latch/version-tag"
  rm -rf -- "${latch:?}/tree"
  rmdir "$latch" || source_code=1
  exit "$source_code"
}
trap finalize EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# Print the version of the packages in the manifest of a commit.
packages_version() { # COMMIT
  git show "$1:Cargo.toml" | sed -nE '/^\[workspace.package\]/,/^\[[^w]/s/^version = "([0-9.]+)"/\1/p'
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
  changed=$(git diff -U0 "$1" "$2" -- Cargo.toml Cargo.lock) || return 1
  local before
  before=$(packages_version "$1") || return 1
  [ "$(packages_version "$2")" = "${before:+$4}" ] || return 1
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
    echo 'error: main debe estar abierto en un worktree'; return 1;
  }
  base=$(git -C "$primary" rev-parse HEAD) || return 1
  git merge-base --is-ancestor "$base" "$ref" || {
    echo "error: main avanzó desde la base del build $ref y ya no es ancestro ($base)";
    echo 'error: no se reutiliza la evidencia del build ni se mueve main; el tag existente se conserva';
    echo 'recuperación: creá una rama desde main, trasladá allí solo los commits de trabajo anteriores al commit de versión, y ejecutá la integración normal para verificar y crear una versión nueva';
    echo 'referencias: main actual y tag del build siguen intactos; revisá git log --graph --decorate antes de elegir los commits';
    return 3;
  }
  git -C "$primary" diff --cached --quiet -- || { echo 'error: el index de main no está limpio'; return 1; }
  git -C "$primary" diff --name-only -z -- > "$latch/rutas" || return 1
  while IFS= read -r -d '' file_path; do
    [ -f "$primary/$file_path" ] && [ ! -L "$primary/$file_path" ] || {
      echo "error: cambio de main no regular o ausente: $file_path"; return 1;
    }
    [ "$(git cat-file -t "$ref:$file_path" 2>/dev/null)" = blob ] || return 1
    anticipated=$(git rev-parse "$ref:$file_path") || return 1
    current_item=$(git -C "$primary" hash-object --no-filters -- "$file_path") || return 1
    [ "$current_item" = "$anticipated" ] || { echo "error: edición diferente en main: $file_path"; return 1; }
    compatible+=("$file_path")
  done < "$latch/rutas"
  if [ "${#compatible[@]}" -gt 0 ]; then
    restore=1
    git -C "$primary" add -- "${compatible[@]}" || return 1
    git -C "$primary" diff --cached --quiet "$ref" -- "${compatible[@]}" || {
      echo 'error: contenido o modos preparados no coinciden con el destino'; return 1;
    }
  fi
  assistance=$(git merge -h 2>&1 || true)
  case "$assistance" in
    *overwrite-ignore*) ;;
    *) echo 'error: git no admite proteger archivos ignorados; actualizá git antes de integrar'; return 1 ;;
  esac
  git -C "$primary" -c merge.autostash=false merge -q --ff-only --no-overwrite-ignore "$ref" || return 1
  restore=0
}

if [ -n "$resume" ]; then
  version=$resume
  accessible_label="refs/tags/v$version"
  [ "$(git cat-file -t "$accessible_label" 2>/dev/null)" = tag ] || { echo 'error: falta tag anotado'; exit 1; }
  [ "$(git for-each-ref --format='%(contents)' "$accessible_label")" = "build $version" ] || {
    echo 'error: el tag no corresponde a un build del integrador'; exit 1;
  }
  destination=$(git rev-parse "$accessible_label^{commit}") || exit 1
  printf '%s\n' "$version" > "$latch/version"
  git show "$destination:VERSION" > "$latch/version-tag" || exit 1
  cmp -s "$latch/version" "$latch/version-tag" || { echo 'error: VERSION no coincide con el tag'; exit 1; }
  git merge-base --is-ancestor "$destination" HEAD || { echo 'error: el build no es ancestro de la rama del agente'; exit 1; }
else
  if ! git rebase main >/dev/null 2>&1; then
    git rebase --abort
    echo 'error: hay conflictos con main. corré git rebase main, resolvelos y reintentá'; exit 1
  fi
  verified=$(git rev-parse HEAD) || exit 1
  scripts/verify_project.sh || { echo 'error: la verificación falló. no se integró nada'; exit 1; }
  # What somebody left meanwhile was not verified, and it stays as it is.
  [ "$(git rev-parse HEAD)" = "$verified" ] && [ -z "$(git status --porcelain)" ] || {
    echo 'error: el árbol cambió durante la verificación. no se integró nada'; exit 1;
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
    echo "error: los paquetes dicen $packaged y la versión es $expected"; exit 1;
  }
  message_body=""
  # The version is signed as the last commit of the branch.
  coauthor=$(git log -1 --format='%(trailers:key=Co-Authored-By,valueonly)' "$branch" | sed -n 1p)
  if [ -n "$coauthor" ]; then message_body=$'\n\n'"Co-Authored-By: $coauthor"; fi
  git commit -q -m "$version: $details$message_body" -- VERSION Cargo.toml Cargo.lock || exit 1
  # Somebody may commit at any moment, so from here on the commit has its own name.
  released=$(git rev-parse HEAD) || exit 1
  only_the_version "$verified" "$released" "$version" "$expected" || {
    echo "error: el commit de versión trae otros cambios; no se etiquetó. para deshacerlo: git reset --soft $verified"
    exit 1
  }
  lock_fits "$released" || {
    echo "error: Cargo.lock no corresponde a la versión; no se etiquetó. para deshacerlo: git reset --soft $verified"
    exit 1
  }
  git tag -a "v$version" -m "build $version" "$released" || exit 1
  destination=$(git rev-parse "refs/tags/v$version^{commit}") || exit 1
fi
advance_main "$destination"
code_progress=$?
if [ "$code_progress" -ne 0 ]; then
  if [ "$code_progress" -eq 3 ]; then
    echo 'error: reconstruí la integración desde main según docs/contributing/recover-integration.md';
  else
    echo "error: no se pudo avanzar main; retomá con scripts/integrate.sh --reanudar $version";
  fi
  exit 1;
fi
echo "listo: integrada la versión $version"
