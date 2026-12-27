# Instalar blindtext en Debian 13 con GNOME, sin compilar (f11.024)

Fecha: 2026-11-20. El paquete se arma en la VM (Debian 13, x86_64) y se instala en una PC de
escritorio igual: el usuario no compila nada. Probado de punta a punta en la VM como lo haría el
usuario: descomprimir, instalar, comprobar que el servicio arranca y habla, desinstalar y comprobar
que todo vuelve.

## El paquete

`blindtext-VERSION-debian13-x86_64.tar.gz` (1,1 MB con 1.02.24). Adentro, una carpeta con:

- `blindtext`: el binario release para `x86-64-v3`, sin dependencias de Rust ni de compiladores.
- `blindtext-generico`: el mismo binario para `x86-64` básico, para procesadores sin AVX2.
- `blindtext.service`: la unidad de `systemd --user` del repositorio (`project_data/systemd/`).
- `instalar.sh` y `desinstalar.sh`: los guiones para el usuario (`project_data/debian/`).
- `instalar-mateo.sh`: instala la voz opcional Mateo con RHVoice.
- `LEEME.txt`: qué hacer, los atajos, cómo volver a Orca y `blindtext config`.

El binario enlaza solo `libc` y `libgcc_s` (`ldd`). Todo lo demás lo abre en tiempo de ejecución:

- `libespeak-ng.so.1` y `libpipewire-0.3.so.0`, con `dlopen` (`ffi_espeak`, `ffi_pipewire`);
- `libxkbcommon.so.0`, también con `dlopen` (`ffi_xkbcommon`);
- `librubberband.so.2` o `librubberband.so.3`, con `dlopen` y solo para cambiar la velocidad o el
  tono de Daniela (`ffi_rubberband`);
- el bus de accesibilidad de at-spi y el administrador de accesibilidad de GNOME, por D-Bus;
- `gsettings`, que el lector solo usa para `diagnostico ajustes`; el instalador lo usa para Orca y
  para la accesibilidad de las aplicaciones.

## Procesadores sin x86-64-v3

El binario principal se compila para `x86-64-v3` (decisión de `docs/decisiones.md`): necesita AVX2,
BMI1, BMI2, FMA, F16C, LZCNT y MOVBE. En un procesador más viejo muere al arrancar con `SIGILL` y el
servicio entra en un bucle de reinicios. Pasó el 2026-12-02 en la notebook de pruebas, un Core 2 Duo
T5670.

Por eso el paquete trae también `blindtext-generico`, compilado con `-C target-cpu=x86-64` en
`target/generico`. `instalar.sh` lee las banderas de `/proc/cpuinfo` (`avx`, `avx2`, `bmi1`, `bmi2`,
`f16c`, `fma`, `abm`, `movbe` y `xsave`) y, si falta alguna, instala el genérico y lo avisa. El
genérico pierde las optimizaciones de la base v3, que no tienen medición propia en ese procesador.

En el Core 2 Duo, Daniela consumió casi dos minutos de CPU en dos minutos de uso sin llegar a hablar.
eSpeak funcionó. El instalador lo advierte cuando elige el genérico.

## Dependencias de Debian

Paquetes que el instalador comprueba e instala si faltan, con `apt-get install` y `sudo`, avisando
antes qué va a instalar:

- `at-spi2-core`: el bus y el registro de accesibilidad. Debian 13 trae la 2.56.2.
- `libespeak-ng1`: el motor de voz (arrastra `espeak-ng-data`).
- `libpipewire-0.3-0t64`: la biblioteca de PipeWire; en Debian 13 el paquete lleva el sufijo `t64`
  y provee `libpipewire-0.3.so.0`.
- `libxkbcommon0`: el mapa de teclas.
- `pipewire-bin` y `wireplumber`: el servidor de audio y su administrador de sesión.
- `gsettings-desktop-schemas` y `libglib2.0-bin`: los esquemas y el comando `gsettings`.
- `librubberband2`: acorta el audio de Daniela en las velocidades altas. Es opcional: si no se puede
  instalar, el instalador lo avisa y sigue.

En un escritorio GNOME normal ya están todos; en la VM no faltaba ninguno.

**At-spi del sistema, no del prefijo.** La VM de pruebas tiene at-spi 2.62 en
`~/.local/opt/blindtext`, que usan las mediciones, pero el lector no lo necesita: corrió la prueba de
punta a punta completa con `BLINDTEXT_PREFIJO_ATSPI=/usr`, es decir con el at-spi 2.56.2 del
sistema, y dio las mismas 17 frases. Por eso el paquete depende de `at-spi2-core` y nada más.

## Mateo con RHVoice

Mateo es la voz en español latinoamericano del [catálogo oficial de RHVoice](https://rhvoice.org/es-voices/).
El [módulo de español](https://github.com/RHVoice/spanish-bin) contempla las variantes peninsular y
latinoamericana. El catálogo español publica Mateo.

El paquete `librhvoice5` de Debian 13 incluye la biblioteca y está en `non-free`. Trixie
publica la versión 1.14.0-2. Los paquetes de esa versión no incluyen el módulo de español ni
Mateo. Para instalar ambos juntos, usá el motor y los datos de la misma revisión de RHVoice.
[Paquetes de Debian 13](https://packages.debian.org/trixie/librhvoice5) ·
[Fuentes y datos de RHVoice 1.18.5](https://github.com/RHVoice/RHVoice/tree/1.18.5).

La API C del motor declara LGPL-2.1-or-later. El módulo de español publica LGPL-2.1. El
repositorio de Mateo declara Unlicense y sus notas de uso permiten usar la base en lectores
de pantalla. [API de RHVoice](https://github.com/RHVoice/RHVoice/blob/1.18.5/src/include/RHVoice.h) ·
[Licencia del módulo español](https://github.com/RHVoice/spanish-bin/blob/deea5fde8453b05486436f30d9647a3e42682dda/LICENSE) ·
[Mateo y notas de uso](https://github.com/RHVoice/mateo-spa/tree/b1b650da4dc93ffac894d03c4b3a20a043dc7f4c).

Después de instalar BlindText, corré estos comandos en la carpeta que descomprimiste:

```sh
sudo apt install build-essential git pkg-config scons
./instalar-mateo.sh
```

El guion verifica la revisión de RHVoice 1.18.5, que fija las revisiones del módulo de español
y de Mateo. Construye el motor en un directorio temporal, instala en
`~/.local/opt/blindtext-rhvoice-1.18.5` y guarda la configuración del servicio para cargar
los datos y la biblioteca de ese prefijo. Selecciona Mateo y reinicia el lector si está activo.
Cuando Mateo o RHVoice no cargan, BlindText avisa y sigue hablando con eSpeak.

Para preparar RHVoice manualmente con un prefijo propio:

```sh
git clone --depth 1 --branch 1.18.5 https://github.com/RHVoice/RHVoice.git rhvoice-mateo
cd rhvoice-mateo
git submodule update --init --depth 1 external/libs/boost src/third-party/cldr \
  data/languages/Spanish data/voices/Mateo
scons -j2 prefix="$HOME/.local/opt/rhvoice-mateo" languages=spanish audio_libs=none install
```

Seleccioná Mateo con `blindtext config poner voz rhvoice`. Para probar el lector desde una
terminal con ese prefijo privado, usá:

```sh
prefijo="$HOME/.local/opt/rhvoice-mateo"
BLINDTEXT_RHVOICE_DATOS="$prefijo/share/RHVoice" \
  LD_LIBRARY_PATH="$prefijo/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" blindtext
```

Para el servicio de usuario, configurá los mismos dos valores en la sección `[Service]` de
un archivo adicional de `blindtext.service`, con rutas absolutas. Reiniciá el lector para
aplicar la selección. Si Mateo o la biblioteca no están disponibles, BlindText anuncia
el respaldo y sigue hablando con eSpeak.

## Qué hace `instalar.sh`

Cada mensaje es una frase corta, una por línea, sin tablas, barras ni colores.

1. Comprueba `/etc/os-release` (Debian 13) y que exista `gnome-shell`; si no, no sigue. Comprueba
   también que esté el binario `blindtext` en la carpeta del paquete.
2. Mira con `dpkg-query` cuáles de los paquetes de arriba faltan y los instala con `sudo apt-get`.
   Si la instalación falla, no sigue.
3. Copia el binario a `~/.local/bin/blindtext` y la unidad a
   `~/.config/systemd/user/blindtext.service`.
4. Guarda el valor de `org.gnome.desktop.a11y.applications screen-reader-enabled` en
   `~/.config/blindtext/orca-antes`. Solo lo hace la primera vez: si el archivo ya existe, no lo
   cambia.
5. Mientras Orca todavía puede leer, indica cómo recuperar su voz desde el escritorio
   (Alt+F2 y `orca --replace`), cómo cerrar BlindText (Insert+Q), cómo ver el registro
   (`journalctl --user -u blindtext -n 40`) y cómo desinstalar. Espera a que aprietes Enter.
6. Activa `screen-reader-enabled` para recibir los eventos de GNOME Shell. Oculta el
   autoarranque de Orca con una entrada `Hidden=true` en la configuración XDG del usuario.
   Si ya había una entrada personal, guarda una copia para restaurarla. La pantalla de ingreso
   usa su propia cuenta y conserva el autoarranque de Orca. [XDG Autostart](https://specifications.freedesktop.org/autostart-spec/latest/).
7. Enciende la accesibilidad de las aplicaciones: `toolkit-accessibility` en `true`. Antes guarda su
   valor en `~/.config/blindtext/toolkit-antes`, solo la primera vez. Sin esto, Firefox y algunos
   toolkits no publican su accesibilidad (decisión d28).
8. Reloads the user manager, clears its failure count, removes the unconditional start link used
   by earlier packages and starts the copied binary.
9. **Red de seguridad**: espera hasta diez segundos a que el servicio quede `active` y con el
   contador de reinicios (`NRestarts`) en cero. Después espera tres segundos más y revisa otra vez:
   tiene que seguir activo y sin reinicios. Activo un instante no alcanza.
10. Once the service is healthy, the installer registers `blindtext-autostart.desktop` in the
    user's XDG autostart directory. GNOME starts or stops BlindText when Screen Reader changes,
    including through Super+Alt+S. In Plasma, the installer points the Screen Reader switch
    (`plasma-kaccess.service`) to a launcher in `~/.local/share/blindtext/plasma/` and turns it on.
    The launcher starts BlindText and stops it when the switch goes off. Running `orca` by hand
    still opens Orca.
11. If startup or registration fails, the installer stops BlindText, restores Orca and exits
    with status 1 after printing the command to inspect the journal.
12. Si detecta Orca en la sesión actual, avisa que Orca sigue leyendo. BlindText toma el teclado
    al volver a ingresar con el autoarranque personal ya oculto.

## La unidad del servicio

El servicio es el mismo del repositorio (`project_data/systemd/blindtext.service`):

- Arranca con `%h/.local/bin/blindtext --compatibilidad orca`. El argumento `orca` hace que
  Chromium y Electron (VS Code) den su árbol de accesibilidad completo: lo miran en la línea de
  comandos (decisión d08). Sin él, las páginas web de Chromium quedan mudas.
- With `Type=notify-reload`, systemd marks the reader active after its accessibility bus and
  audio stream are ready. The reader loop refreshes a ten-second watchdog.
- `Restart=always` y `RestartSec=0.1`: si falla, se levanta solo en unas décimas de segundo.
- `StartLimitIntervalSec=0`: sin límite de reintentos.
- `RestartPreventExitStatus=0`: Insert+Q sale con código 0 y no se revive, porque es una salida
  pedida (decisión 0056 y f11.019).
- The reader starts after `graphical-session.target` and stops with it. The unit requests
  `at-spi-dbus-bus.service` and `pipewire.service`, and is ordered after `dbus.socket`,
  `pipewire.service` and `wireplumber.service`.
- The service journal retains systemd failure and restart entries. The unit discards application
  stdout and stderr and sets its core dump limit to zero.
- La afinidad, la porción de CPU y el tiempo real los pide el lector al arrancar. systemd no fija
  Nice ni política de planificación.

El lector no escribe en el registro al arrancar: el saludo es voz. Por eso la comprobación del
servicio es el estado y el contador de reinicios, no una línea del diario.

## Qué hace `desinstalar.sh`

1. Stops and disables the service, removes the unit, binary, GNOME autostart entry and Plasma launcher, then
   reloads the user manager.
2. Accesibilidad de las aplicaciones: si `toolkit-antes` decía `false`, la vuelve a `false`. Si
   decía `true` o no se pudo leer, la deja como está. Después borra `toolkit-antes`.
3. Orca, según `orca-antes`:
   - Si estaba encendido (`true`), lo vuelve a encender, espera tres segundos a que arranque y
     recién ahí dice «Orca debería estar hablando de nuevo.».
   - Si estaba apagado (`false`), no lo enciende y lo dice al final.
   - Si no se sabe cómo estaba, dice «No sé cómo estaba Orca antes de instalar.» y no lo toca.
   Después borra `orca-antes`.
4. Dice lo que queda por decir: que ya está desinstalado, dónde quedaron las preferencias y qué
   hacer si Orca no habla. No borra `~/.config/blindtext/config.toml`. No desinstala los paquetes
   de Debian que instaló el instalador.

Los mensajes importantes se dicen después de devolver Orca, porque mientras blindtext se desinstala
nadie lee la terminal.

## Linux Mint con Cinnamon

El paquete de Debian 13 también sirve en Ubuntu 26.04 y en Linux Mint 27. Cinnamon no le da las teclas a
los lectores, así que el instalador agrega al usuario al grupo `blindtext` e instala la regla udev de la
sección siguiente. El permiso vale desde el próximo arranque: por eso al final pide reiniciar. El
desinstalador lo quita. Probado el 2026-12-26 en una Lenovo con Mint 27 y en una sesión de Cinnamon 6.4
de Debian 13 (check-cinnamon.py).

## Teclado en Sway, Hyprland y Xfce

GNOME y KDE Plasma le dan las teclas al lector sin configurar nada. Sway,
Hyprland y los escritorios de X11, como Xfce, no tienen ese servicio. Ahí el
lector lo reemplaza si un administrador instala la regla udev optativa y
agrega al usuario al grupo `blindtext`. [Pasos y permisos](../../recursos/udev/LEEME.md).

Los miembros de ese grupo pueden leer lo que se escribe en el teclado, así
que solo conviene agregar a quien use el lector en esas sesiones. Si el
lector se cierra, el teclado vuelve a la normalidad en el momento.

## Orca y las páginas web

- No hace falta desinstalar Orca. El instalador solo apaga su arranque automático y lo deja
  instalado, como respaldo. Con Super+Alt+S vuelve en cualquier momento.
- El instalador deja encendida la accesibilidad de las aplicaciones (`toolkit-accessibility`) para
  que las páginas web hablen con blindtext.
- Si una página de Firefox o de Chromium no dice nada, cerrá el navegador y volvé a abrirlo: los
  navegadores revisan la accesibilidad al arrancar.

## Atajos del lector

- La tecla del lector es Insert, por omisión.
- En una portátil se puede usar Bloq Mayús en vez de Insert, con la preferencia `tecla-lector`
  (valores: `insert`, `bloqueo-mayusculas` o `ambas`). Ver «Preferencias».
- El Insert del teclado numérico también sirve cuando la preferencia incluye Insert (`insert` o
  `ambas`).
- Insert y flecha abajo: decir todo desde la posición.
- Insert y tabulador: dónde estoy.
- Insert y Q: cerrar el lector. Dice «Lector cerrado.» y termina.

Para volver a arrancarlo después de cerrarlo: `systemctl --user start blindtext`.

## Preferencias

Las preferencias se guardan en `~/.config/blindtext/config.toml`.

- `blindtext config ver`: dice cada preferencia con su valor.
- `blindtext config lista`: dice qué valores admite cada una.
- `blindtext config poner CLAVE VALOR`: guarda una preferencia.

Un cambio se toma al recargar el servicio. Para usar Bloq Mayús como tecla del lector:

  blindtext config poner tecla-lector bloqueo-mayusculas
  systemctl --user reload blindtext

Para cambiar la pausa entre segmentos:

  blindtext config poner pausa-maxima-ms 80
  systemctl --user reload blindtext

La pausa máxima entre segmentos es de 60 milisegundos por omisión. Es el silencio más largo que el
lector deja entre las partes de una frase. Subirla separa más las partes; bajarla las pega más.
Hay otras dos preferencias: `eco` y `pausa-final-ms`. `blindtext config lista` dice qué admite cada
una. Una opción agregada en la unidad del servicio manda sobre el archivo (decisión 0062).

## Si blindtext no habla

Primero, probá reiniciarlo:

  systemctl --user restart blindtext

Si sigue sin hablar, mirá qué dice el registro:

  journalctl --user -u blindtext -n 40

Para frenarlo y volver a Orca:

  systemctl --user stop blindtext

Después, apretá Alt+F2, escribí `orca --replace` y apretá Enter.

## Volver a Orca en un apuro

- Apretá Alt+F2, escribí `orca --replace` y apretá Enter. BlindText cede el teclado cuando
  detecta Orca en el bus de sesión. [Opciones de inicio de Orca](https://help.gnome.org/orca/introduction.html).
- Para restaurar el autoarranque y el valor que tenía la clave de GNOME antes de instalar,
  usá `./desinstalar.sh`.

## La prueba de punta a punta en la VM

La prueba del 2026-11-20 usó el instalador de 1.02.24, que apagaba la clave de GNOME.
En la cuenta `blindtext` de la VM se comprobó:

1. `tar -xzf` en una carpeta limpia y `./instalar.sh` bajo un bus de sesión (por ssh no hay sesión
   gráfica; en un escritorio GNOME el bus ya está). El instalador dijo que no faltaba ningún paquete,
   copió, guardó el estado de Orca, dijo lo importante, apagó la clave y dejó el servicio
   habilitado y activo. Salida 0 y contador de reinicios en cero.
2. El servicio andando con el binario instalado: con PipeWire y un sumidero nulo en la sesión del
   usuario, `pw-cat` grabó el monitor al reiniciar el servicio y el audio no fue silencio (máximo
   0,84): el lector saludó y habló desde el servicio de systemd, no desde una terminal.
3. La prueba de punta a punta estricta con el binario instalado (`--binario ~/.local/bin/blindtext`)
   dio las 17 frases del esperado.
4. **Fallo del servicio**: con la unidad enmascarada (`systemctl --user mask blindtext`), el
   instalador no logró arrancarla, apagó el servicio, volvió a encender Orca
   (`screen-reader-enabled` en `true`), dijo qué pasó y terminó con código 1. Es el mismo camino que
   se usa si el servicio queda en un bucle de reinicios. Sin PipeWire en la sesión el lector no
   falla: arranca igual y espera el audio, así que el fallo se probó forzando la unidad; el error
   viejo `pipewire.creacion_salida` se había visto con PipeWire presente y sin sumidero, y ahora no
   se reproduce en la VM.
5. `./desinstalar.sh`: servicio inactivo y «not-found», binario y unidad borrados, `orca-antes`
   borrado y la clave de Orca de vuelta en su valor anterior; los mensajes finales se dicen después
   de que Orca vuelve.

Al terminar se devolvió la cuenta de la VM a su estado anterior (clave en `false`, binario y unidad
que ya existían de la sesión de f11.019) y se pararon el bus, PipeWire y WirePlumber de la sesión
que se habían arrancado para la prueba. Se instaló `dbus-user-session` en la VM para poder levantar
el bus de sesión por ssh; queda instalado.

## Límites

- Todo se probó en la VM con un sumidero nulo y el teclado virtual de Mutter, no en la PC del
  usuario: no hay tarjeta de sonido real ni dispositivo de entrada real.
- La prueba con el servicio usó una sesión de usuario levantada por ssh, no un login gráfico: la
  parte de `graphical-session.target` y el arranque al iniciar sesión no se vieron en vivo, solo
  `enable --now` y `.wants` del gestor.
- Super+Alt+S se comprobó como atajo configurado; no se apretó.
- El instalador no verifica que el lector hable al final. Comprueba que el servicio quede activo y
  sin reinicios; el registro se mira con `journalctl --user -u blindtext`.
