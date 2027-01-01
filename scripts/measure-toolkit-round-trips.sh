#!/bin/sh
# f06.030 and f06.031: bus round trips per focus, hits of the mirror and of the key to first sound,
# by toolkit, with blindtext and with orca in the same run. Linux only.
#
# usage: scripts/measure-toolkit-round-trips.sh DIRECTORY [--toolkits "gtk3 gtk4 qt firefox chromium"]
#        [--recorridos "tab flecha"] [--sujetos "blindtext orca"] [--teclas N] [--intervalo-ms MS]
#        [--binario PATH]
#
# routes: tab (12 buttons, the virtual keyboard sends Tab) and arrow (list of 40 rows, down arrow).
# The application is `scripts/application-toolkit.py` (gtk3, gtk4, qt) or a page written by
# `scripts/toolkit-page.py` in firefox or chromium (only one at a time: the VM has 3 GiB). Each
# combination is one run of `scripts/measure-external-focus.sh` with --aplicacion, and leaves
# DIRECTORY/TOOLKIT-TRAVERSAL-SUBJECT.{interno,teclas,tramos,notas,...}. A failing run is noted in
# DIRECTORY/fallos.txt and does not stop the others. Each run takes the VM's lock on its own (the
# whole script is not wrapped).

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
directory=${1:-}
[ -n "$directory" ] || { sed -n '2,15p' "$0"; exit 2; }
shift || true
toolkits="gtk3 gtk4 qt firefox chromium"
traversals="tab flecha"
subjects="blindtext orca"
keycaps=12
interval=6000
binary=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --toolkits) toolkits=$2; shift 2 ;;
    --recorridos) traversals=$2; shift 2 ;;
    --sujetos) subjects=$2; shift 2 ;;
    --teclas) keycaps=$2; shift 2 ;;
    --intervalo-ms) interval=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done
[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
for amount in "$keycaps" "$interval"; do
  case "$amount" in '' | *[!0-9]* | 0*) echo "error: --teclas and --intervalo-ms need an integer above zero" >&2; exit 2 ;; esac
done
# Without one of each there is nothing to measure, and the results of before are not touched.
for names in "$toolkits" "$traversals" "$subjects"; do
  case "$names" in *[![:space:]]*) ;; *) echo "error: --toolkits, --recorridos and --sujetos need at least one element" >&2; exit 2 ;; esac
done
# The arrows start on the first of forty rows, and one more would find nothing new.
case " $traversals " in
  *" flecha "*) [ "$keycaps" -le 39 ] || { echo "error: there is room for 39 arrows, not for $keycaps" >&2; exit 2; } ;;
esac
# What the keys take, with room for the start and the end of the session.
limit=$((keycaps * interval / 1000 + 300))
[ -n "$binary" ] || binary="$directory_script/../target/release/blindtext"
mkdir -p "$directory" || exit 2
directory=$(CDPATH='' cd -- "$directory" && pwd)
pages=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-paginas.XXXXXX") || exit 2
trap 'rm -rf "$pages"' 0

failed=0
: >"$directory/fallos.txt" || exit 2
# The runs of this time that ended well: the folder may have others from before.
: >"$directory/corridas.txt" || exit 2
for toolkit in $toolkits; do
  for traversal in $traversals; do
    case "$traversal" in tab) operation_mode=controles ;; flecha) operation_mode=lista ;; *) echo "error: traversal $traversal" >&2; exit 2 ;; esac
    case "$toolkit" in
      gtk3 | gtk4 | qt)
        reader_command="QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 QT_QPA_PLATFORM=wayland exec python3 $directory_script/application-toolkit.py $toolkit $operation_mode 1000" ;;
      firefox | chromium)
        python3 "$directory_script/toolkit-page.py" "$operation_mode" "$pages/$operation_mode.html" || exit 2
        if [ "$toolkit" = firefox ]; then
          reader_command="GNOME_ACCESSIBILITY=1 MOZ_ENABLE_WAYLAND=1; perfil=$pages/perfil-ff-\$\$; mkdir -p \$perfil; export GNOME_ACCESSIBILITY MOZ_ENABLE_WAYLAND; exec firefox-esr --no-remote --kiosk --profile \$perfil file://$pages/$operation_mode.html"
        else
          reader_command="exec chromium --ozone-platform=wayland --force-renderer-accessibility --user-data-dir=$pages/perfil-ch-\$\$ --no-first-run --no-default-browser-check --disable-gpu --kiosk file://$pages/$operation_mode.html"
        fi ;;
      *) echo "error: toolkit $toolkit" >&2; exit 2 ;;
    esac
    for subject in $subjects; do
      object_name="$toolkit-$traversal-$subject"
      echo "== $object_name $(date -Is)"
      # mutter's virtual keyboard sometimes does not open under load: it is repeated up to three
      # times.
      for attempt in 1 2 3; do
        flock -o "$HOME/verificar.cerrojo" nice -n 19 timeout "$limit" "$directory_script/measure-external-focus.sh" --sujeto "$subject" --escenario "$traversal" \
          --eventos "$keycaps" --intervalo-teclas-ms "$interval" --binario "$binary" \
          --aplicacion "$reader_command" --salida "$directory/$object_name" >"$directory/$object_name.salida" 2>&1
        current_status=$?
        [ "$current_status" -ne 0 ] && grep -q "the virtual keyboard could not be opened" "$directory/$object_name.salida" && continue
        break
      done
      if [ "$current_status" -ne 0 ]; then
        failed=1
        echo "$object_name: failed with code $current_status (attempts: $attempt)" >>"$directory/fallos.txt"
      else
        echo "$object_name" >>"$directory/corridas.txt"
      fi
      # no browser or application from the run should be left behind (the VM is small).
      sleep 3
    done
  done
done
exit "$failed"
