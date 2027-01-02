# shellcheck shell=sh
# The sound of the system. The reader speaks through PipeWire, and with PulseAudio beside it both want the
# sound card, so the reader may be left without a voice.
# shellcheck disable=SC2154 # package-dependencies.sh gives package_manager, requirements and optional

# Tell whether PulseAudio is installed and PipeWire does not take its place in this session.
has_pulseaudio() {
  runtime_package_installed pulseaudio &&
    [ "$(administrator is-active pipewire-pulse.service 2>/dev/null)" != active ]
}

# The packages of PulseAudio that the change takes away. The file stays until PipeWire sounds, so a change that was
# cut is known the next time, also without the process.
sound_change="$HOME/.config/blindtext/pulseaudio-packages"

# Ask apt what the whole installation would do. It fails if nobody can know.
plan_sound_change() {
  # shellcheck disable=SC2046,SC2086 # the lists are split by words on purpose
  sound_plan=$(LC_ALL=C apt-get -s install $(missing_packages $requirements pipewire-audio $optional) 2>/dev/null)
}

# Print what the change would take away: the packages of PulseAudio, or the other ones.
lost_packages() { # pulseaudio | others
  printf '%s\n' "$sound_plan" | while read -r action bundle _; do
    [ "$action" = Remv ] || continue
    case "$bundle" in
      pulseaudio | pulseaudio-*) [ "$1" != pulseaudio ] || printf ' %s' "$bundle" ;;
      *) [ "$1" != others ] || printf ' %s' "$bundle" ;;
    esac
  done
}

# Keep what is needed to go back to PulseAudio if PipeWire does not sound.
prepare_way_back() {
  pulse_packages=$(lost_packages pulseaudio)
  [ -n "$pulse_packages" ] || pulse_packages=' pulseaudio'
  mkdir -p -- "${sound_change%/*}" && printf '%s\n' "$pulse_packages" >"$sound_change" || return 1
  # shellcheck disable=SC2086 # the list is split by words on purpose
  download_runtime_packages $pulse_packages
}

# Ask the user for the change, and add it to the packages that are needed. Without it nothing is installed.
offer_pipewire() {
  has_pulseaudio || return 0
  say "Tu sistema usa PulseAudio para el sonido, y el lector habla por PipeWire."
  say "Con los dos a la vez te podés quedar sin voz."
  if [ "$package_manager" != apt ]; then
    say "Si el lector no se oye, cambiá PulseAudio por PipeWire y reiniciá la computadora."
    return 0
  fi
  if ! plan_sound_change; then
    say "No pude mirar cómo cambiarlo. Corré sudo apt update y después ./instalar.sh."
    return 1
  fi
  lost=$(lost_packages others)
  if [ -n "$lost" ]; then
    say "Para cambiarlo habría que sacar también:$lost"
    say "No sigo, para no romper nada."
    return 1
  fi
  say "Voy a poner PipeWire en lugar de PulseAudio. Tus programas siguen sonando."
  say "Para seguir, apretá Enter. Para dejar todo como está, escribí no y apretá Enter."
  # an input that ends, or an answer without its Enter, is not a yes
  if ! read -r answer; then
    say "No recibí tu respuesta, así que no cambié nada."
    return 1
  fi
  case "$answer" in
    '' | [sS] | [sS][iIíÍ]) ;;
    *)
      say "No cambié nada."
      return 1
      ;;
  esac
  if ! prepare_way_back; then
    say "No pude guardar los paquetes de PulseAudio para poder volver. No cambié nada."
    rm -f -- "$sound_change"
    return 1
  fi
  requirements="$requirements pipewire-audio"
}

# Tell whether PulseAudio still sounds in this session although its package is gone.
pulseaudio_is_left() {
  pgrep -u "$(id -u)" -x pulseaudio >/dev/null 2>&1 && ! runtime_package_installed pulseaudio
}

# Give the sound of this session to PipeWire. PulseAudio goes on until PipeWire is there, because Orca may be
# speaking through it. If PipeWire does not sound, PulseAudio comes back.
switch_sound_server() {
  if runtime_package_installed pulseaudio; then
    rm -f -- "$sound_change"
    return 0
  fi
  [ -e "$sound_change" ] || pulseaudio_is_left || return 0
  if start_pipewire; then
    rm -f -- "$sound_change"
    return 0
  fi
  if restore_pulseaudio; then
    say "PipeWire no dio sonido, así que volví a poner PulseAudio."
    rm -f -- "$sound_change"
  else
    say "PipeWire no dio sonido, y no pude volver a poner PulseAudio."
  fi
  return 1
}

# Start PipeWire in the place of PulseAudio, and wait until there is where to speak.
start_pipewire() {
  administrator daemon-reload || return 1
  administrator start pipewire.service wireplumber.service || return 1
  administrator stop pulseaudio.socket pulseaudio.service >/dev/null 2>&1 || true
  # the desktop may have started it without its service
  ! pulseaudio_is_left || pkill -u "$(id -u)" -x pulseaudio || return 1
  administrator start pipewire-pulse.socket pipewire-pulse.service || return 1
  waits=0
  until wpctl inspect @DEFAULT_AUDIO_SINK@ >/dev/null 2>&1; do
    [ "$waits" -lt 20 ] || return 1
    sleep 0.5
    waits=$((waits + 1))
  done
}

# Put PulseAudio back with the packages that were kept, and wait until it runs.
restore_pulseaudio() {
  [ "$package_manager" = apt ] || return 1
  pulse_packages=$(cat -- "$sound_change" 2>/dev/null) || pulse_packages=pulseaudio
  # shellcheck disable=SC2086 # the list is split by words on purpose
  install_runtime_packages $pulse_packages || return 1
  administrator daemon-reload || return 1
  administrator stop pipewire-pulse.socket pipewire-pulse.service >/dev/null 2>&1 || true
  administrator start pulseaudio.socket pulseaudio.service || return 1
  waits=0
  until pulseaudio --check 2>/dev/null; do
    [ "$waits" -lt 20 ] || return 1
    sleep 0.5
    waits=$((waits + 1))
  done
}
