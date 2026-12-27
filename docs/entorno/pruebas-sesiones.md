# pruebas reales de sesiones en la vm (1.00.56)

registro de cada punto de f00.030 a f00.035, probado en la vm `blindtext@vm`. cada sesión corrió con `timeout 90` y `nice -n 19`, y se consultó desde dentro de su bus d-bus aislado.

- f00.030 gnome: `scripts/session-gnome.sh` levantó gnome-shell headless. `at-spi-bus-launcher` corre dentro de la sesión, `org.a11y.Bus.GetAddress` devuelve la dirección del bus a11y y `org.a11y.atspi.Registry` responde con `ChildCount` 2. resultado: completo.
- f00.031 kwin: `scripts/session-kwin.sh` levantó kwin_wayland con `--virtual`. `at-spi-bus-launcher` corre, `GetAddress` responde y el registro da `ChildCount` 1. resultado: completo.
- f00.032 sway: `scripts/session-sway.sh` levantó sway con backend headless, salida HEADLESS-1. `at-spi-bus-launcher` corre, `GetAddress` responde y el registro da `ChildCount` 0, sin aplicaciones accesibles abiertas. resultado: sway verificado; niri sin comprobar porque no está en debian y el modo anidado no sirve para headless.
- f00.033 las tres: gnome y kwin completos; sway verificado sin aplicaciones. niri pendiente. resultado: pendiente.
- f00.034 keyboardmonitor en gnome: intento 1 buscó `org.gnome.Mutter.DebugControl` en el bus de sesión y devolvió `ServiceUnknown`. intento 2 listó los nombres del bus y no aparecieron ni `org.gnome.Mutter.DebugControl` ni `org.freedesktop.a11y.KeyboardMonitor`. resultado: pendiente, motivo: ninguno de los dos nombres aparece en el bus de sesión de gnome headless tras dos intentos.
- f00.035 sumidero nulo: `scripts/audio-null.sh -- sh -c ...` levantó pipewire privado e imprimió `listo: sumidero nulo blindtext.audio.nulo`. `pw-cli ls Node` dentro de la sesión muestra el nodo `blindtext.audio.nulo` con `media.class = "Audio/Sink"`. resultado: completo.

limpieza: se detuvieron solo los procesos lanzados por estas pruebas (gnome, kwin, sway, at-spi y dbus privados). el `pipewire-pulse` del usuario (pid 50329) no se tocó.

## corrección del coordinador sobre f00.034

- el intento anterior buscó el nombre equivocado. el nombre en el bus es `org.freedesktop.a11y.Manager`, ruta `/org/freedesktop/a11y/Manager`, y existe en gnome 48.7 headless.
- sin reclamar nombre, `WatchKeyboard` da `AccessDenied`, como dice la referencia 05.
- reclamando `org.gnome.Orca.KeyboardMonitor`: `RequestName` da 1, y `WatchKeyboard`, `SetKeyGrabs` con insert y `UnwatchKeyboard` responden bien. la decisión d07 funciona en gnome real.
- por eso las pruebas no necesitan la opción de depuración de mutter. `org.gnome.Mutter.DebugControl` no apareció en esta sesión.
- `org.freedesktop.a11y.PointerLocator` no existe en mutter 48.7: `UnknownMethod`. la revisión con mouse en wayland pide un gnome más nuevo.
- sigue sin probarse que `KeyEvent` llegue con teclas reales: hace falta una prueba con teclado virtual, en f08.

## dbus-broker en la vm (f02.031)

- estado: pendiente. `BLINDTEXT_BUS=broker` no se implementó.
- motivo: `dbus-broker-launch` necesita un socket de escucha pasado por activación de systemd (`LISTEN_FDS`) y además una conexión al bus de sesión del lanzador. dos intentos en la vm 2026-11-02, con socket creado en python y `LISTEN_FDS=1`, `LISTEN_PID` propio:
  - intento 1: el proceso no terminó y no dejó salida útil; se detuvo sin procesos propios vivos.
  - intento 2: `ERROR launcher_connect ... No such file or directory`, y el kernel de la vm no tiene soporte de apparmor para dbus.
- sin systemd no se logró lanzar el broker con un bus privado. no se fuerza más.
- las pruebas siguen corriendo contra `dbus-daemon` (1.16.2 en la vm); `dbus-broker` está instalado (versión 37) pero sin uso en las pruebas.
