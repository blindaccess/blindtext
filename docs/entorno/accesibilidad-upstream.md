# entorno de prueba de accesibilidad upstream

## decisión de fuente

la vm debian 13.7 tiene at-spi2-core 2.56.2 y orca 48.1; no satisface f00.025, que pide at-spi2-core 2.62 o posterior y orca 51. la receta instala ambos en `~/.local/opt/blindtext`, sin copiar nada a `/usr`, reemplazar bibliotecas del sistema ni habilitar servicios globales.

para f00.025 basta orca 51; la receta usa el último lanzamiento estable publicado, 51.1, y fija ambos tarballs con sus sumas oficiales:

- el directorio oficial de [at-spi2-core 2.62](https://download.gnome.org/sources/at-spi2-core/2.62/) publica `2.62.0.tar.xz` y su `2.62.0.sha256sum`. también publica `2.62.0.1` y `2.62.1`.
- el directorio oficial de [orca 51](https://download.gnome.org/sources/orca/51/) publica `orca-51.1.tar.xz` y su `.sha256sum`. f00.025 pide orca 51 y 51.1 lo satisface.
- `docs/fuentes.md` identifica además los commits `98a7248` (at-spi2-core, 2026-10-23) y `c91ce17` (orca, 2026-10-30). el [calendario de gnome](https://release.gnome.org/calendar/) programa orca 51.2 para el 2026-11-21, así que el snapshot 51.2 citado no tiene todavía tarball ni suma oficiales. esta receta no afirma reproducir esos snapshots; se fija en las versiones de tarball publicadas que sirven al punto f00.025.

el script descarga tarball y sidecar oficiales, exige que el sidecar contenga el nombre esperado y valida esa entrada con `sha256sum -c`. no usa hashes inventados ni instala bibliotecas en rutas del sistema.

## compatibilidad y dependencias

orca 51.1 requiere meson para compilar; en ejecución usa python 3, pygobject, gtk 3 y at-spi2-core 2.58.6 o posterior compilado con soporte python. su `meson.build` requiere python 3.10 o posterior y meson 1.0 o posterior. por versión, at-spi2-core 2.62.0 supera el mínimo de at-spi; 2.56.2 no. el readme upstream documenta `-Dmathcat=false` para omitir la compilación predeterminada de mathcat y no exigir cargo.

debian 13 ofrece glib 2.84.4, gobject-introspection 1.84.0, meson 1.7.0, ninja 1.12.1 y python 3.13. las versiones superan los mínimos identificados para las fuentes publicadas: at-spi requiere glib 2.62 o posterior; orca requiere python 3.10 y meson 1.0 o posteriores. por esos mínimos no hace falta actualizar glib ni cambiar de distribución. esto es una lectura de metadatos y opciones, no una compilación comprobada; root debe confirmar la resolución real de dependencias al ejecutar el script en la vm.

lista para que root instale en la vm, usando apt y sin ejecutar sudo durante la compilación:

- herramientas: `build-essential`, `meson`, `ninja-build`, `pkgconf`, `gettext`, `curl`, `ca-certificates`, `xz-utils`.
- desarrollo de at-spi: `libglib2.0-dev`, `libdbus-1-dev`, `libxml2-dev`, `libx11-dev`, `libxi-dev`, `libxtst-dev`, `libatk1.0-dev`, `gobject-introspection`, `libgirepository1.0-dev`.
- desarrollo y ejecución de orca: `libgtk-3-dev`, `python3`, `python3-gi`, `python3-dbus`, `python3-babel`, `python3-louis`, `python3-speechd`, `gsettings-desktop-schemas`.
- opcionales según las pruebas: `python3-brlapi`, `python3-dasbus`, `python3-psutil`, `python3-setproctitle`, `gpaste`, `speech-dispatcher`.

`libsystemd-dev` solo hace falta si se habilita la integración de unidades de usuario systemd. no habilitar ni instalar unidades del prefijo en la sesión normal. no añadir `cargo` si se configura orca con `-Dmathcat=false`.

## receta de instalación aislada

instalar las dependencias de la lista anterior con apt como root. luego ejecutar `scripts/prepare-accessibility.sh` como usuario normal. el script descarga y valida las versiones oficiales 2.62.0 y 51.1, crea el prefijo `~/.local/opt/blindtext`, y compila e instala con meson/ninja sin `sudo`. configura at-spi con `gtk2_atk_adaptor=false` y coloca el archivo de unidad de usuario de systemd bajo su directorio temporal de trabajo para que la limpieza lo elimine; no habilita ni instala unidades en el perfil del usuario. configura orca con `mathcat=false`.

las opciones del script están documentadas por los proyectos: `gtk2_atk_adaptor` es la opción meson para omitir el adaptador gtk2, `systemd_user_dir` es el directorio de instalación de la unidad user, y orca documenta `mathcat=false`. el script no descarga subproyectos de meson automáticamente. si meson detecta una dependencia faltante o un mínimo superior a la vm, registrar el nombre y mínimo exacto y parar; no actualizar glib, python ni bibliotecas del sistema para forzarlo.

meson instala la biblioteca y el typelib dentro del prefijo. con `--libdir=lib`, las rutas esperadas son `~/.local/opt/blindtext/lib` y `~/.local/opt/blindtext/lib/girepository-1.0`; comprobar el registro de instalación de meson antes de lanzar nada. el módulo python de orca también se instala bajo el prefijo: obtener su directorio exacto del registro de instalación y añadirlo a `PYTHONPATH`, sin adivinar entre `site-packages` y `dist-packages`.

## lanzamiento solo en sesión de prueba

no usar estas variables en la sesión normal de gnome. iniciar una sesión separada con su propio bus y, dentro de ella, lanzar orca y las aplicaciones de prueba bajo el mismo entorno. preservar las rutas del sistema al final para que la vm siga encontrando gtk, python y sus typelibs:

```sh
prefijo="$HOME/.local/opt/blindtext"
export LD_LIBRARY_PATH="$prefijo/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export GI_TYPELIB_PATH="$prefijo/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}"
export XDG_DATA_DIRS="$prefijo/share${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}:/usr/local/share:/usr/share"
pythonpaths=$(find "$prefijo/lib" -type d \
  \( -name site-packages -o -name dist-packages \) -print | paste -sd:)
test -n "$pythonpaths" || { echo "no se encontró el módulo python instalado en el prefijo" >&2; exit 1; }
export PYTHONPATH="$pythonpaths${PYTHONPATH:+:$PYTHONPATH}"

prueba=$(mktemp -d)
trap 'rm -rf "$prueba"' EXIT
export XDG_CONFIG_HOME="$prueba/config"
export XDG_CACHE_HOME="$prueba/cache"
export XDG_STATE_HOME="$prueba/state"
mkdir -p "$XDG_CONFIG_HOME/dconf" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
printf 'user-db:user\n' > "$prueba/dconf-profile"
export DCONF_PROFILE="$prueba/dconf-profile"

dbus-run-session -- bash
```

dentro del shell abierto, comprobar primero que `python3` importa `gi`, que el namespace `Atspi` carga desde el typelib del prefijo, y que `ldd` sobre `$prefijo/lib/libatspi.so` resuelve sus dependencias. después iniciar la aplicación accesible de prueba y orca desde ese mismo shell. salir del shell para cerrar el bus; el `trap` elimina solo los datos temporales de esa sesión. esta receta no activa el autostart del usuario ni cambia sus claves dconf persistentes.

si el prefix runtime intenta iniciar el bus de accesibilidad del escritorio anfitrión o no aparecen aplicaciones de prueba, la sesión no está aislada correctamente: no continuar en la sesión diaria ni tocar los servicios del sistema.

## fuentes primarias

- [código de at-spi2-core](https://gitlab.gnome.org/GNOME/at-spi2-core), commit citado `98a7248`; [tarball y suma 2.62.0](https://download.gnome.org/sources/at-spi2-core/2.62/at-spi2-core-2.62.0.tar.xz) y [sidecar](https://download.gnome.org/sources/at-spi2-core/2.62/at-spi2-core-2.62.0.sha256sum); [opciones meson](https://github.com/GNOME/at-spi2-core/blob/2.62.0/meson_options.txt), espejo de solo lectura de gnome.
- [código de orca](https://gitlab.gnome.org/GNOME/orca), commit citado `c91ce17`; [tarball y suma 51.1](https://download.gnome.org/sources/orca/51/orca-51.1.tar.xz) y [sidecar](https://download.gnome.org/sources/orca/51/orca-51.1.sha256sum); [readme](https://github.com/GNOME/orca/blob/51.1/README.md) y [`meson.build`](https://github.com/GNOME/orca/blob/51.1/meson.build), espejos de solo lectura de gnome.
- [calendario oficial de lanzamientos de gnome](https://release.gnome.org/calendar/).
- [metadatos oficiales de construcción de at-spi2-core en ubuntu questing](https://packages.ubuntu.com/source/questing/at-spi2-core) declaran glib 2.62 como mínimo; [glib de debian trixie](https://packages.debian.org/trixie/libglib2.0-dev), [gobject-introspection](https://packages.debian.org/trixie/gobject-introspection), [meson](https://packages.debian.org/trixie/meson) y [python 3.13](https://packages.debian.org/trixie/python3.13) documentan las versiones del entorno disponible.
