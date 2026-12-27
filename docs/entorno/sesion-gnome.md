# sesión gnome wayland aislada

`f00.030` agrega `scripts/session-gnome.sh` para iniciar gnome shell en modo headless, con un monitor virtual y un bus de sesión d-bus nuevo. se usa para pruebas que necesitan un compositor wayland de gnome sin cambiar la sesión gráfica de la persona.

## requisitos

- linux con `gnome-shell`, `dbus-run-session`, `setsid` de util-linux, `mktemp`, `dirname`, `cat`, `ps`, `tr` y `sleep` en `path`.
- una versión de gnome shell cuyo mutter acepte `--headless`, `--wayland` y `--virtual-monitor ANCHOxALTO`.
- soporte de renderizado disponible para mutter. que el proceso pueda arrancar en una máquina sin monitor físico depende del backend y los controladores instalados.

la documentación vigente de gnome shell explica el uso de `dbus-run-session` para ejecutar una instancia wayland; no enumera las opciones headless. la documentación oficial de desarrollo de mutter 47.6 sí ejemplifica `gnome-shell --headless --virtual-monitor 1280x720` dentro de un bus d-bus separado. el lanzador agrega `--wayland` para indicar explícitamente el backend pedido en este hito. las opciones pueden variar entre versiones distribuidas; si la versión instalada las rechaza, el script propaga el error de gnome shell.

fuentes primarias consultadas:

- [gnome shell: building and running](https://github.com/GNOME/gnome-shell/blob/main/docs/building-and-running.md), rama principal, consultada el 2026-11-01.
- [mutter 47.6: building and running](https://chromium.googlesource.com/external/gitlab.gnome.org/GNOME/mutter/+/refs/tags/upstream/47.6/doc/building-and-running.md), documentación upstream publicada en el espejo de solo lectura de gnome.
- [dbus-run-session](https://dbus.freedesktop.org/doc/dbus-run-session.1.html), manual oficial de d-bus.

## uso

desde la raíz del workspace:

```sh
scripts/session-gnome.sh
```

la resolución inicial es `1280x720`. se puede elegir otra con `--resolucion`, por ejemplo `scripts/session-gnome.sh --resolucion 1600x900`. `--ayuda` muestra el uso. el proceso queda en primer plano mientras dura la sesión; `ctrl+c` la termina. el código de salida refleja el resultado de la sesión.

## aislamiento y limpieza

el lanzador no cambia `HOME`, por lo que las aplicaciones todavía pueden leer la configuración personal ubicada allí. separa los directorios de runtime, configuración, caché, datos y estado con `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` y `XDG_STATE_HOME`, todos dentro de un directorio temporal privado con permisos de usuario. `dbus-run-session` crea el bus temporal y se eliminan las direcciones de bus y pantalla heredadas.

la gestión común de `scripts/lib/session-isolated.sh` coloca el bus y sus procesos en una sesión y grupo nuevos con `setsid`. ante `hup`, `int`, `term` o al terminar gnome shell, envía `term` solamente al grupo registrado por ese lanzador. espera hasta dos segundos; si quedan procesos, envía `kill` a ese mismo grupo y espera de forma acotada para recoger el proceso directo. al final elimina el directorio temporal. no busca procesos por nombre ni señala el grupo de la terminal u otros procesos del usuario. un hijo que se desacople deliberadamente creando otra sesión queda fuera de ese grupo y no puede ser alcanzado por esta limpieza.

## validación

la sintaxis y los argumentos se verificaron en macos con `sh -n` y dobles. no se probó en linux la sesión real, la creación del monitor virtual, el arranque de at-spi ni la limpieza de procesos reales. validar allí antes de marcar `f00.030` como comprobado. los resultados de dobles están en pruebas-sesion-gnome.txt. el lanzador no activa ni modifica la sesión gráfica del usuario.
