# sesiones niri y sway

`f00.032` pedía lanzadores para niri y sway. sway sí ofrece un arranque automatizado con backend headless. niri no documenta un backend headless equivalente; su modo anidado abre una ventana dentro de otro compositor. por eso el lanzador de niri sirve solo para pruebas de desarrollo y este punto no queda completo para headless.

## niri: ventana anidada, sin headless

fuentes oficiales actuales consultadas el 2026-11-01:

- [niri: getting started](https://github.com/niri-wm/niri/blob/main/docs/wiki/Getting-Started.md): recomienda iniciar la sesión desde un gestor de sesiones o una tty; también documenta el modo ventana dentro de un escritorio existente y advierte que es principalmente para desarrollo y que tiene problemas con atajos.
- [niri: configuración](https://niri-wm.github.io/niri/Configuration%3A-Introduction.html): documenta `--config` y el uso de `XDG_CONFIG_HOME`.
- [niri: outputs](https://niri-wm.github.io/niri/Configuration%3A-Outputs.html): los outputs se emparejan con monitores y modos conectados; no ofrece una salida virtual headless.

`scripts/session-niri.sh` exige un socket wayland anfitrión real, crea un enlace dentro del runtime privado y ejecuta niri sin `--session`, con una configuración vacía aislada. evita la configuración del usuario y no exporta entorno a systemd ni al bus anfitrión. **abre una ventana visible en el escritorio anfitrión** si se ejecuta desde allí; por eso no se ejecutó durante esta tanda.

este modo no sirve para validar de forma concluyente captura de atajos, monitorización global del teclado o una sesión real headless. la prueba de `f00.032` para niri queda pendiente de una máquina con DRM/monitor virtual a nivel de kernel o de una decisión que acepte las limitaciones del modo anidado. no se inventó una opción `--headless`.

## sway: backend headless

fuentes primarias consultadas el 2026-11-01:

- [wlroots: variables de entorno](https://github.com/swaywm/wlroots/blob/master/docs/env_vars.md): enumera `WLR_BACKENDS=headless`, `WLR_LIBINPUT_NO_DEVICES=1` y `WLR_HEADLESS_OUTPUTS`. el repositorio de github es el espejo archivado del proyecto migrado; el parser actual de backend se confirma en [backend.c](https://github.com/swaywm/wlroots/blob/master/backend/backend.c) y la opción de no fallar sin dispositivos se confirma en [backend.c de libinput](https://github.com/swaywm/wlroots/blob/master/backend/libinput/backend.c).
- [sway: server.c, rama principal](https://github.com/swaywm/sway/blob/master/sway/server.c): sway agrega una salida de respaldo headless de `800x600`.
- [sway: configuración](https://github.com/swaywm/sway/blob/master/sway/sway.5.scd): describe el archivo de configuración. el lanzador usa `--config /dev/null`, una opción también presente en la interfaz actual de sway, para no cargar el archivo personal ni el archivo del sistema.

`scripts/session-sway.sh` establece `WLR_BACKENDS=headless` y `WLR_LIBINPUT_NO_DEVICES=1`; usa la salida de respaldo de `800x600` que crea sway. no fija `WLR_HEADLESS_OUTPUTS`: sway ya proporciona una salida y no es necesario pedir otra cantidad. usa `/dev/null` como configuración explícita para que no se ejecuten comandos de inicio del usuario.

## aislamiento

ambos scripts reutilizan `scripts/lib/session-isolated.sh`: bus temporal con `dbus-run-session`, `setsid`, directorio runtime privado y directorios XDG privados. no cambian `HOME`, de modo que procesos que consulten directamente la configuración personal desde ese directorio pueden leerla. el proceso permanece en primer plano; `ctrl+c` termina el grupo privado con TERM y, tras dos segundos, KILL si hiciera falta.

## validación en linux pendiente

se verificaron sintaxis, argumentos, entorno, argumentos del compositor y archivos de configuración con dobles; los registros están en pruebas-sesion-niri-sway.txt. la ejecución real aún requiere que la raíz pruebe en linux:

- sway: que `WLR_BACKENDS=headless` inicie, informe el output `FALLBACK` de `800x600`, y permita conectarse a su socket wayland.
- sway: que `WLR_LIBINPUT_NO_DEVICES=1` evite el error de ausencia de dispositivos.
- sway: que no se cargue una configuración personal ni se inicien procesos ajenos.
- niri: solo si se decide probarlo, hacerlo desde un compositor anfitrión; aparecerá una ventana de niri y los atajos pueden estar limitados. no ejecutar esta prueba como evidencia de headless.
- en las sesiones que sí se validen: revisar los controles futuros de at-spi y `gdbus` en el punto `f00.033`.

los lanzadores no activan ni cambian una sesión por sí mismos; ejecutarlos es una decisión explícita de quien los invoca. el modo niri anidado sí crea una ventana en la sesión anfitriona.
