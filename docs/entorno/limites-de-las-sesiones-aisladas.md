# límites de las sesiones aisladas

`scripts/lib/session-isolated.sh` lo usan `audio-null.sh`, `session-gnome.sh`, `session-kwin.sh`, `session-niri.sh` y `session-sway.sh`. aísla los directorios xdg, el bus de sesión y el grupo de procesos. no es un contenedor. hay dos límites que conviene tener presentes.

## el bus de sistema sigue alcanzable

- el aislamiento reemplaza el bus de sesión, pero no toca `DBUS_SYSTEM_BUS_ADDRESS` ni `/run/dbus/system_bus_socket`. un programa lanzado dentro de la sesión puede hablar con el bus de sistema del equipo: logind, networkmanager, upower, polkit, systemd.
- tampoco se cambia `HOME`, ni se corta la red, ni se esconde el sistema de archivos.
- por eso la sesión aislada sirve para no pisar el escritorio del usuario con sockets, configuración y procesos, y no sirve para ejecutar código no confiable.
- se limpian de la herencia `DBUS_SESSION_BUS_ADDRESS`, `AT_SPI_BUS_ADDRESS`, `WAYLAND_DISPLAY`, `WAYLAND_SOCKET`, `DISPLAY`, `PIPEWIRE_RUNTIME_DIR`, `PIPEWIRE_REMOTE`, `SWAYSOCK` y `NIRI_SOCKET`, para que ningún cliente caiga por descuido en el compositor, el audio o el sway del usuario.

## un SIGKILL al lanzador deja el grupo vivo

- la limpieza corre en un `trap` del lanzador: ante `TERM`, `INT`, `HUP` o la salida normal, manda `TERM` al grupo propio, espera un plazo corto, escala a `KILL` si hace falta y borra el directorio temporal. durante esa limpieza las señales repetidas se ignoran, para que un segundo `TERM` no la corte a medias.
- un `SIGKILL` no se puede atrapar. si algo mata al lanzador con `KILL`, o el equipo se queda sin memoria y el kernel lo elige, no corre ningún `trap`: el grupo de procesos (compositor, bus, pipewire) y el directorio `blindtext-sesion-*` quedan vivos.
- la automatización tiene que envolver al lanzador en `timeout`, que manda `TERM` y no `KILL` salvo con `--kill-after`, y así deja que la limpieza se ejecute: `timeout 600 scripts/audio-null.sh -- COMANDO`. si hay que usar `--kill-after`, el plazo tiene que dejar tiempo de sobra para la escalada, de unos tres segundos.
- si de todos modos quedó un grupo huérfano, se lo busca por el directorio de la sesión: el archivo `grupo` dentro de `blindtext-sesion-*` guarda el pgid. no se busca por nombre de proceso.
