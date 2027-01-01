#!/usr/bin/env bash
# computes the new blindtext version according to docs/versionado.md Usage: scripts/version.sh
# punto|fase|hito|ver
set -euo pipefail
# shellcheck source=lib/workspace_version.sh
. "$(dirname -- "${BASH_SOURCE[0]}")/lib/workspace_version.sh"

root=$(git rev-parse --show-toplevel 2>/dev/null) || {
  echo "error: not a git repository. Run the script inside the project" >&2
  exit 1
}

if [ $# -ne 1 ]; then
  echo "error: the argument is missing. Use: punto, fase, hito or ver" >&2
  exit 1
fi

operation_mode="$1"
case "$operation_mode" in
  punto|fase|hito|ver) ;;
  *)
    echo "error: invalid argument '$operation_mode'. Use: punto, fase, hito or ver" >&2
    exit 1
    ;;
esac

file_item="$root/VERSION"
if [ ! -f "$file_item" ]; then
  echo "error: the VERSION file is missing at the root of the repository" >&2
  exit 1
fi

current_item=$(head -n 1 "$file_item")
re='^([0-9]+)\.([0-9][0-9])\.([0-9][0-9])$'
if ! [[ "$current_item" =~ $re ]]; then
  echo "error: VERSION has a wrong format ('$current_item'). It has to be x.yy.zz, such as 1.00.00" >&2
  exit 1
fi

# 10# forces base 10 so that 08 and 09 are not read as octal.
x=$((10#${BASH_REMATCH[1]}))
yy=$((10#${BASH_REMATCH[2]}))
zz=$((10#${BASH_REMATCH[3]}))

case "$operation_mode" in
  punto)
    zz=$((zz + 1))
    if [ "$zz" -gt 99 ]; then
      zz=0
      yy=$((yy + 1))
    fi
    if [ "$yy" -gt 99 ]; then
      yy=0
      x=$((x + 1))
    fi
    ;;
  fase)
    yy=$((yy + 1))
    zz=0
    if [ "$yy" -gt 99 ]; then
      yy=0
      x=$((x + 1))
    fi
    ;;
  hito)
    x=$((x + 1))
    yy=0
    zz=0
    ;;
esac

new_instance=$(printf '%d.%02d.%02d' "$x" "$yy" "$zz")

if [ "$operation_mode" != "ver" ]; then
  cargo_file="$root/Cargo.toml"
  # a folder that is only of this run, where nothing of others can have these names
  reserved=$(mktemp -d "$root/.version.XXXXXX") || exit 1
  tmp="$reserved/manifest"
  before="$reserved/before"
  tmp_version="$reserved/version"
  is_saved=0
  # Both files change or none does: a manifest whose version could not follow goes back.
  give_back() {
    if [ "$is_saved" -eq 1 ] && [ -f "$tmp_version" ]; then
      mv -f -- "$before" "$cargo_file" || {
        echo "error: the previous manifest is in $before" >&2
        return
      }
    fi
    rm -rf -- "$reserved"
  }
  trap give_back EXIT
  trap 'exit 143' HUP INT TERM
  printf '%s\n' "$new_instance" > "$tmp_version"
  if [ -f "$cargo_file" ]; then
    semver=$(printf '%d.%d.%d' "$x" "$yy" "$zz")
    # The manifest has exactly one version of the workspace. Otherwise nothing changes.
    if ! replace_workspace_version "$semver" < "$cargo_file" > "$tmp"; then
      echo "error: [workspace.package] of Cargo.toml does not have exactly one version" >&2
      exit 1
    fi
    cp -p -- "$cargo_file" "$before"
    is_saved=1
    mv -f -- "$tmp" "$cargo_file"
  fi
  mv -f -- "$tmp_version" "$file_item"
fi

echo "version: $new_instance"
