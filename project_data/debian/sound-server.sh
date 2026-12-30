# shellcheck shell=sh
# The sound of the system. The reader speaks through PipeWire, and with PulseAudio beside it both want the
# sound card, so the reader may be left without a voice.
# shellcheck disable=SC2154 # package-dependencies.sh gives package_manager and requirements

# Tell whether PulseAudio is installed and PipeWire does not take its place in this session.
has_pulseaudio() {
  runtime_package_installed pulseaudio &&
    [ "$(administrator is-active pipewire-pulse.service 2>/dev/null)" != active ]
}

# Print what the change would take away besides PulseAudio. It fails if nobody can know.
lost_with_pulseaudio() {
  sound_plan=$(LC_ALL=C apt-get -s install pipewire-audio 2>/dev/null) || return 1
  printf '%s\n' "$sound_plan" | while read -r action bundle _; do
    case "$action $bundle" in
      "Remv pulseaudio" | "Remv pulseaudio-"*) ;;
      Remv\ *) printf ' %s' "$bundle" ;;
    esac
  done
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
  if ! lost=$(lost_with_pulseaudio); then
    say "No pude mirar cómo cambiarlo. Corré sudo apt update y después ./instalar.sh."
    return 1
  fi
  if [ -n "$lost" ]; then
    say "Para cambiarlo habría que sacar también:$lost"
    say "No sigo, para no romper nada."
    return 1
  fi
  say "Voy a poner PipeWire en lugar de PulseAudio. Tus programas siguen sonando."
  say "Para seguir, apretá Enter. Para dejar todo como está, escribí no y apretá Enter."
  read -r answer || answer=
  case "$answer" in
    [nN]*)
      say "No cambié nada."
      return 1
      ;;
  esac
  requirements="$requirements pipewire-audio"
}

# Tell whether PulseAudio still sounds in this session although its package is gone.
pulseaudio_is_left() {
  pgrep -u "$(id -u)" -x pulseaudio >/dev/null 2>&1 && ! runtime_package_installed pulseaudio
}

# Give the sound of this session to PipeWire. PulseAudio goes on until PipeWire is there, because Orca may be
# speaking through it.
switch_sound_server() {
  pulseaudio_is_left || return 0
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
