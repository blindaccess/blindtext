#!/bin/sh
# regression: every download by prepare-accessibility.sh has a connection deadline and a total
# deadline.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
temporary=$(mktemp -d "${TMPDIR:-/tmp}/pruebas-preparar-accesibilidad.XXXXXXXX")
trap 'rm -rf "$temporary"' 0 HUP INT TERM
mkdir "$temporary/bin" "$temporary/home"

# test curl: records its arguments and fails, so the script ends at the first download.
cat > "$temporary/bin/curl" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$CURL_LOG"
exit 22
EOF
for tool in meson ninja pkg-config; do
  printf '#!/bin/sh\nexit 0\n' > "$temporary/bin/$tool"
done
chmod 700 "$temporary/bin/"*

export CURL_LOG="$temporary/curl.log" HOME="$temporary/home" TMPDIR="$temporary"
: > "$CURL_LOG"
set +e
PATH="$temporary/bin:$PATH" bash "$root/scripts/prepare-accessibility.sh" > "$temporary/salida" 2>&1
current_status=$?
set -e
[ "$current_status" -ne 0 ] || { printf 'fallo: el curl de prueba falla y el script debía abortar\n' >&2; exit 1; }
[ -s "$CURL_LOG" ] || { printf 'fallo: el script no llegó a descargar nada\n' >&2; cat "$temporary/salida" >&2; exit 1; }
while IFS= read -r text_line; do
  case "$text_line" in *--connect-timeout\ *) ;; *) printf 'fallo: curl sin --connect-timeout: %s\n' "$text_line" >&2; exit 1 ;; esac
  case "$text_line" in *--max-time\ *) ;; *) printf 'fallo: curl sin --max-time: %s\n' "$text_line" >&2; exit 1 ;; esac
done < "$CURL_LOG"
printf 'correcto: las descargas llevan plazo de conexión y plazo total\n'
