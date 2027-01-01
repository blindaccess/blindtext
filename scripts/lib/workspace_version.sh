# shellcheck shell=sh
# The version of the packages in a manifest of Cargo, which is the only one of its section
# [workspace.package]. The manifest comes by the input.

# Print the manifest with another version and nothing else changed. Without exactly one version it fails.
replace_workspace_version() { # VERSION
  awk -v nv="$1" '
    /^[ \t]*\[/ { insec = ($0 ~ /^[ \t]*\[[ \t]*workspace[ \t]*\.[ \t]*package[ \t]*\][ \t]*(#.*)?$/) }
    insec && /^[ \t]*version[ \t]*=[ \t]*"[^"]*"/ {
      sub(/"[^"]*"/, "\"" nv "\"")
      hecho++
    }
    { print }
    END { exit hecho != 1 }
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
