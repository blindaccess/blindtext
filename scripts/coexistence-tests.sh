#!/bin/sh
# Real tests of coexistence with another reader on the keyboard monitor (f08.002).
#
# usage: scripts/coexistence-tests.sh [--ayuda] [--escenario suelta|orca-aparece]
#          [--binario PATH] [--salida PREFIX]
#
# Runs in an isolated session (its own session bus, PipeWire with a null sink, and headless
# gnome-shell). `suelta`: a stand-in process holds org.gnome.Orca.KeyboardMonitor and then releases
# it; blindtext says once that another reader has it, is silent until then, and must take the
# keyboard and say «Lector activo.». `orca-aparece`:
# blindtext holds the keyboard and then a process appears with Orca's service name; blindtext must
# yield and release the name.
#
# Leaves the sink audio in PREFIX.pcm to correlate the phrases with scripts/correlate-phrase.py,
# and the detail in PREFIX.log.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

scenario=suelta
binary=$directory_script/../target/debug/blindtext
output_result=$PWD/convivencia
internal=0

usage_text() {
  cat <<'EOF'
usage: scripts/coexistence-tests.sh [--ayuda] [--escenario suelta|orca-aparece]
         [--binario PATH] [--salida PREFIX]

`--escenario suelta` (default): another reader has the keyboard monitor and releases it; blindtext
has to take it and say «Lector activo.». `--escenario orca-aparece`: blindtext has the keyboard and
the service of Orca appears; blindtext has to yield and release the name.
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --ayuda | -h) usage_text; exit 0 ;;
    --interno) internal=1; shift ;;
    --escenario) scenario=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    *) session_error "unknown argument: $1" ;;
  esac
done

case "$scenario" in
  suelta | orca-aparece) ;;
  *) session_error "invalid scenario: use suelta or orca-aparece" ;;
esac

if [ "$internal" -eq 0 ]; then
  exec "$directory_script/audio-null.sh" -- "$0" --interno --escenario "$scenario" \
    --binario "$binary" --salida "$output_result"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh. Everything launched
# with setsid opens its own group: it is recorded so it is always killed, even if the test fails.
groups=
clean_up() {
  trap '' HUP INT TERM
  for object_group in $groups; do
    /bin/kill -TERM -- "-$object_group" 2>/dev/null
  done
  sleep 1
  for object_group in $groups; do
    /bin/kill -KILL -- "-$object_group" 2>/dev/null
  done
}
trap clean_up 0
trap 'exit 143' HUP INT TERM

wait_file() { # wait_file ARCHIVO PATRON DECIMAS
  wait_period=0
  until grep -q "$2" "$1" 2>/dev/null; do
    [ "$wait_period" -lt "$3" ] || return 1
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
}

[ -x "$binary" ] || session_error "the program does not exist: $binary"
registration=$output_result.log
: >"$registration"

# Audio: wireplumber and gnome-shell in the isolated session.
export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber did not set the default sink" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
wait_period=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$wait_period" -lt 200 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null
sleep 6

account_owner() {
  gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.GetNameOwner org.gnome.Orca.KeyboardMonitor 2>/dev/null
}

# Tell whether the keyboard monitor has an owner. Without a bus that answers there is no answer.
monitor_has_owner() {
  gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.gnome.Orca.KeyboardMonitor 2>/dev/null
}

setsid python3 "$directory_script/recording-sink.py" "$output_result.bloques" \
  --crudo "$output_result.pcm" --silencio-ms 1 \
  >"$XDG_RUNTIME_DIR/grabador.out" 2>"$XDG_RUNTIME_DIR/grabador.err" &
recorder=$!
groups="$groups $recorder"
wait_file "$XDG_RUNTIME_DIR/grabador.out" '^listo' 150 || {
  echo "error: the recorder got no audio from the sink" >&2
  cat "$XDG_RUNTIME_DIR/grabador.err" >&2
  exit 1
}

owner_pid=
claim() { # claim NAME [WAIT_MS]
  setsid python3 "$directory_script/fork-name.py" "$1" ${2:+"$2"} \
    >"$XDG_RUNTIME_DIR/tenedor.log" 2>&1 &
  owner_pid=$!
  groups="$groups $owner_pid"
}

outcome=falla
released_ns=
case "$scenario" in
  suelta)
    claim org.gnome.Orca.KeyboardMonitor
    wait_file "$XDG_RUNTIME_DIR/tenedor.log" '^reclamado:.* 1$' 100 || {
      echo "error: the holder did not claim the monitor" >&2
      exit 1
    }
    echo "with the holder: $(account_owner)" | tee -a "$registration"
    started_ns=$(python3 -c 'import time; print(time.monotonic_ns())')
    setsid "$binary" >"$output_result.lector" 2>&1 &
    screen_reader=$!
    groups="$groups $screen_reader"
    # the notice has time to end, and then there is silence
    sleep 11
    kill -0 "$screen_reader" 2>/dev/null || { echo "error: the reader died too early" >&2; exit 1; }
    echo "blindtext running: $(account_owner)" | tee -a "$registration"
    released_ns=$(python3 -c 'import time; print(time.monotonic_ns())')
    kill -TERM "$owner_pid" 2>/dev/null
    wait "$owner_pid" 2>/dev/null
    sleep 5
    after=$(account_owner)
    echo "after releasing: $after" | tee -a "$registration"
    case_reader=$(kill -0 "$screen_reader" 2>/dev/null && echo vivo || echo muerto)
    echo "reader: $case_reader" | tee -a "$registration"
    # The new owner is this reader, and it says so: a silent one would leave the user without help.
    owner=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
      --method org.freedesktop.DBus.GetConnectionUnixProcessID org.gnome.Orca.KeyboardMonitor 2>/dev/null |
      grep -oE '[0-9]+,' | tr -d ,)
    greeted=$(python3 "$directory_script/correlate-phrase.py" "$output_result.pcm" "Lector activo." \
      --desde-ns "$released_ns" --hasta-ns "$(python3 -c 'import time; print(time.monotonic_ns())')" --umbral 0.4)
    echo "owner: $owner of $screen_reader; greeting: $greeted" | tee -a "$registration"
    case "$greeted" in
      inicio_ns=*) [ "$owner" = "$screen_reader" ] && [ "$case_reader" = vivo ] && outcome=ok ;;
    esac
    ;;
  orca-aparece)
    setsid "$binary" >"$output_result.lector" 2>&1 &
    screen_reader=$!
    groups="$groups $screen_reader"
    # A neural voice may take some seconds to load before the reader asks for the keyboard.
    before=
    wait_period=0
    while [ -z "$before" ] && [ "$wait_period" -lt 60 ]; do
      sleep 0.5
      kill -0 "$screen_reader" 2>/dev/null || { echo "error: the reader died when it started" >&2; exit 1; }
      before=$(account_owner)
      wait_period=$((wait_period + 1))
    done
    echo "blindtext alone: $before" | tee -a "$registration"
    claim org.gnome.Orca1.Service
    wait_file "$XDG_RUNTIME_DIR/tenedor.log" '^reclamado:.* 1$' 100 || {
      echo "error: the one that acts as Orca did not take its name" >&2
      exit 1
    }
    sleep 4
    kill -0 "$screen_reader" 2>/dev/null || { echo "error: the reader died when Orca appeared" >&2; exit 1; }
    after=$(monitor_has_owner)
    echo "with orca, the owner of the monitor: $after" | tee -a "$registration"
    # Yielding means the name is free while the reader is still alive.
    had=no
    case "$before" in "(':"*) had=si ;; esac
    if [ "$had" = si ] && [ "$after" = '(false,)' ]; then
      outcome=ok
    fi
    ;;
esac

kill -TERM "$screen_reader" 2>/dev/null
wait_period=0
while kill -0 "$screen_reader" 2>/dev/null && [ "$wait_period" -lt 50 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
kill -KILL "$screen_reader" 2>/dev/null
wait "$screen_reader" 2>/dev/null
sleep 1
kill -TERM "$recorder" 2>/dev/null
wait "$recorder" 2>/dev/null
# Whoever has the keyboard is the one that speaks: after its notice the reader does not talk over it,
# nor says that it is active.
if [ -n "$released_ns" ]; then
  early=$(sed -n 's/^bloque ns=\([0-9]*\) .*/\1/p' "$output_result.bloques" | awk \
    -v released="$released_ns" '$1 < released && $1 > released - 3e9 { early++ } END { print early + 0 }')
  echo "blocks with sound right before releasing: $early" | tee -a "$registration"
  greeted=$(python3 "$directory_script/correlate-phrase.py" "$output_result.pcm" "Lector activo." \
    --desde-ns "$started_ns" --hasta-ns "$released_ns" --umbral 0.4 --completa)
  echo "greeting before releasing: $greeted" | tee -a "$registration"
  # The user has to know why the reader is quiet: its notice is heard once, and not again.
  notice="Otro programa tiene el teclado. BlindText lo tomará cuando quede libre."
  noticed=$(python3 "$directory_script/correlate-phrase.py" "$output_result.pcm" "$notice" \
    --desde-ns "$started_ns" --hasta-ns "$released_ns" --umbral 0.4)
  echo "notice of the busy keyboard: $noticed" | tee -a "$registration"
  case "$noticed" in
    inicio_ns=*)
      notice_ns=${noticed#inicio_ns=}
      repeated=$(python3 "$directory_script/correlate-phrase.py" "$output_result.pcm" "$notice" \
        --desde-ns "$((${notice_ns%% *} + 1000000000))" --hasta-ns "$released_ns" --umbral 0.4)
      echo "the same notice again: $repeated" | tee -a "$registration"
      case "$repeated" in "sin_correlacion "*) ;; *) outcome=falla ;; esac
      ;;
    *) outcome=falla ;;
  esac
  case "$early $greeted" in "0 sin_correlacion "*) ;; *) outcome=falla ;; esac
fi
echo "scenario: $scenario" | tee -a "$registration"
echo "result: $outcome" | tee -a "$registration"
[ "$outcome" = ok ]
