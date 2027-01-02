# shellcheck shell=sh
# The version of the packages in a manifest of Cargo, which is the only one of its section
# [workspace.package]. The manifest comes by the input.

# Print the manifest with another version and nothing else changed, also its last newline or the lack of it.
# Without exactly one version it fails.
replace_workspace_version() { # VERSION
  # the shell takes the last newlines away, so a mark goes after them
  manifest=$(cat; printf x) || return 1
  manifest=${manifest%x}
  ending=
  case $manifest in *"
") ending=1 ;; esac
  printf '%s' "$manifest" | awk -v nv="$1" -v ending="$ending" '
    /^[ \t]*\[/ { insec = ($0 ~ /^[ \t]*\[[ \t]*workspace[ \t]*\.[ \t]*package[ \t]*\][ \t]*(#.*)?$/) }
    insec && /^[ \t]*version[ \t]*=[ \t]*"[^"]*"/ {
      sub(/"[^"]*"/, "\"" nv "\"")
      hecho++
    }
    { printf "%s%s", (NR > 1 ? "\n" : ""), $0 }
    END { if (ending) print ""; exit hecho != 1 }
  '
}

# Print that version, or nothing if the manifest does not have exactly one.
read_workspace_version() {
  awk '
    /^[ \t]*\[/ { insec = ($0 ~ /^[ \t]*\[[ \t]*workspace[ \t]*\.[ \t]*package[ \t]*\][ \t]*(#.*)?$/) }
    insec && /^[ \t]*version[ \t]*=[ \t]*"[^"]*"/ { split($0, parts, "\""); version = parts[2]; hecho++ }
    END { if (hecho == 1) print version }
  '
}
