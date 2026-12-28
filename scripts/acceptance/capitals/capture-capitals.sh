#!/usr/bin/env bash
set -euo pipefail

# Move right through "aBcDe" in a Chromium text area with the capitals preference set to $3.
code=$(cd "$1" && pwd)
output=$(mkdir -p "$2" && cd "$2" && pwd)
style=$3
reader=$(realpath "$4")
pages=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-capitals.XXXXXX")
trap 'rm -rf "$pages"' EXIT
mkdir -p "$pages/profile"
cat > "$pages/page.html" <<'HTML'
<!DOCTYPE html><html lang="es"><head><meta charset="utf-8"><title>mayúsculas</title></head>
<body><textarea autofocus aria-label="campo">aBcDe</textarea>
<script>const t = document.querySelector("textarea"); t.focus(); t.setSelectionRange(0, 0);</script></body></html>
HTML
application="exec chromium --ozone-platform=wayland --force-renderer-accessibility --user-data-dir=$pages/profile \
--no-first-run --no-default-browser-check --disable-gpu --kiosk file://$pages/page.html"

# The diagnostic ignores the preferences file, so the style goes on its command line.
wrapper="$pages/reader.sh"
cat > "$wrapper" <<WRAPPER
#!/usr/bin/env bash
if [[ "\${1:-}" == diagnostico ]]; then
    exec "$reader" "\$@" --capitals $style
fi
exec "$reader" "\$@"
WRAPPER
chmod +x "$wrapper"
timeout -k 10s 200s "$code/scripts/measure-external-focus.sh" --sujeto blindtext --escenario corte \
    --eventos 4 --tecla-corte ff53 --binario "$wrapper" --aplicacion "$application" \
    --salida "$output/run" > "$output/run.log" 2>&1 || { tail -5 "$output/run.log"; exit 1; }
grep -o 'frase=.*' "$output/run.interno"
# The other styles have no tone, and are only listened to.
[ "$style" != tono ] || python3 -I "$code/scripts/acceptance/capitals/judge-capitals.py" "$output/run"
