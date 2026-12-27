# sesión kwin wayland aislada

`f00.031` agrega `scripts/session-kwin.sh` para iniciar `kwin_wayland` con el backend virtual y un bus d-bus nuevo. sirve para pruebas de accesibilidad con kwin sin activar ni modificar la sesión gráfica de la persona.

## opciones verificadas

la fuente actual de `kwin_wayland` en el repositorio oficial de kde define `--virtual` como renderizado en un framebuffer virtual. también define `--width` y `--height` para el tamaño de ventana; esas opciones tienen valores predeterminados de 1024 y 768. el backend virtual construye una salida de ese tamaño. el lanzador usa exactamente esas opciones y no pasa `--wayland`, que no aparece en la interfaz actual de opciones del compositor: `kwin_wayland` ya es el compositor wayland.

fuentes primarias consultadas el 2026-11-01:

- [kwin: main_wayland.cpp, rama principal](https://github.com/KDE/kwin/blob/master/src/main_wayland.cpp), definición del parser, descripción de `--virtual`, valores de ancho/alto y selección del backend virtual.
- [dbus-run-session](https://dbus.freedesktop.org/doc/dbus-run-session.1.html), manual oficial de d-bus.

## requisitos y uso

se requiere linux con `kwin_wayland`, `dbus-run-session`, `setsid` de util-linux, `mktemp`, `dirname`, `cat`, `ps`, `tr` y `sleep` en `path`.

desde la raíz del workspace:

```sh
scripts/session-kwin.sh
```

la resolución predeterminada es `1024x768`. se puede cambiar, por ejemplo, con `scripts/session-kwin.sh --resolucion 1600x900`. `--ayuda` muestra el uso. el proceso queda en primer plano y `ctrl+c` lo termina. el resultado de kwin se devuelve como código de salida.

## aislamiento y limpieza

no se reemplaza `HOME`: las aplicaciones aún pueden leer de la configuración personal allí ubicada. sí se aíslan `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` y `XDG_STATE_HOME` en un directorio temporal privado. se eliminan las direcciones heredadas del bus y de las pantallas; `dbus-run-session` crea un bus nuevo.

el helper compartido `scripts/lib/session-isolated.sh` mantiene el proceso en un grupo nuevo. al recibir una señal o terminar kwin, envía `term` al grupo propio y espera hasta dos segundos. si siguen quedando procesos, envía `kill` solo a ese grupo y limita también la espera para recoger el proceso directo. elimina el directorio temporal al salir. no busca ni mata procesos del usuario por nombre. los procesos que se hayan desacoplado en otra sesión quedan fuera del grupo.

## validación pendiente

la sintaxis, los argumentos y el aislamiento se verificaron en macos con dobles; kwin real, su salida virtual, at-spi y el manejo de señales todavía requieren ejecución en linux. no marcar `f00.031` como probado hasta esa validación. los resultados de los dos lanzadores están en pruebas-sesion-gnome.txt.
