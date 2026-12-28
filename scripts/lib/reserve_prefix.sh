# shellcheck shell=sh
# Tell whether there is a PREFIX-N.* file. The prefix is compared as text, never as a pattern.
prefix_taken() { # PREFIX-N
  for entry in "$1".*; do
    if [ -e "$entry" ] || [ -h "$entry" ]; then return 0; fi
  done
  return 1
}

# Give the first PREFIX-N that nobody uses, and keep it with an empty PREFIX-N.log of this run.
reserve_prefix() { # PREFIX
  number=1
  while :; do
    if ! prefix_taken "$1-$number"; then
      if (set -C; : >"$1-$number.log") 2>/dev/null; then
        printf '%s\n' "$1-$number"
        return 0
      fi
      # Only a name that another run took first is worth another try.
      if [ ! -e "$1-$number.log" ] && [ ! -h "$1-$number.log" ]; then
        printf 'error: no se pudo crear %s\n' "$1-$number.log" >&2
        return 1
      fi
    fi
    number=$((number + 1))
  done
}
