#!/bin/sh
# regression: every download by prepare-accessibility.sh has a connection deadline and a total
# deadline.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
temporary=$(mktemp -d "${TMPDIR:-/tmp}/pruebas-preparar-accesibilidad.XXXXXXXX")
trap 'rm -rf "$temporary"' 0 HUP INT TERM
mkdir "$temporary/bin" "$temporary/home"

# test curl: records its arguments and gives a file with its sum, so every download is reached.
cat > "$temporary/bin/curl" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$CURL_LOG"
while [ "$1" != --output ]; do shift; done
case "$2" in
  *.sha256sum) cd "${2%/*}" && name=${2##*/} && sha256sum "${name%.sha256sum}" > "$2" ;;
  *) echo contents > "$2" ;;
esac
EOF
for tool in tar ninja pkg-config; do
  printf '#!/bin/sh\nexit 0\n' > "$temporary/bin/$tool"
done
# the build is not part of this test
printf '#!/bin/sh\nexit 1\n' > "$temporary/bin/meson"
chmod 700 "$temporary/bin/"*

export CURL_LOG="$temporary/curl.log" HOME="$temporary/home" TMPDIR="$temporary"
: > "$CURL_LOG"
set +e
PATH="$temporary/bin:$PATH" bash "$root/scripts/prepare-accessibility.sh" > "$temporary/output" 2>&1
current_status=$?
set -e
[ "$current_status" -ne 0 ] || { printf 'failure: the test meson fails and the script had to stop\n' >&2; exit 1; }
[ -s "$CURL_LOG" ] || { printf 'failure: the script did not get to download anything\n' >&2; cat "$temporary/output" >&2; exit 1; }
[ "$(sort -u "$CURL_LOG" | wc -l)" -eq 4 ] || { printf 'failure: the four downloads were not seen\n' >&2; cat "$temporary/output" >&2; exit 1; }
while IFS= read -r text_line; do
  case "$text_line" in *--connect-timeout\ [1-9]*) ;; *) printf 'fallo: curl sin --connect-timeout: %s\n' "$text_line" >&2; exit 1 ;; esac
  case "$text_line" in *--max-time\ [1-9]*) ;; *) printf 'fallo: curl sin --max-time: %s\n' "$text_line" >&2; exit 1 ;; esac
done < "$CURL_LOG"
printf 'passed: the downloads have a limit to connect and a total one\n'
