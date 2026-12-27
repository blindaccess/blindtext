# Regla udev opcional para blindtext

La regla concede al grupo dedicado `blindtext` lectura de nodos evdev que `input_id` clasifica como teclados (`ID_INPUT_KEYBOARD=1`), y escritura de `/dev/uinput`. Evdev queda como `root:blindtext` con modo `0640`; uinput queda como `root:blindtext` con modo `0620` (root puede leer y escribir; el grupo puede escribir).

La clasificación evita aplicar la regla evdev a punteros que no sean identificados también como teclado. La regla sola no activa la captura. Desde el 2026-12-23 el lector la aprovecha en las sesiones sin teclado accesible propio (Sway, Hyprland y las de X11, como Xfce): captura los teclados del usuario y devuelve por uinput lo que no usa. En GNOME y KDE no captura nada. Ver la [decisión 0120](../../docs/decisiones/0120-own-keyboard-monitor.md). Cualquier proceso ejecutado por un miembro de `blindtext` podrá leer esos nodos de teclado y escribir en uinput; el permiso es del grupo, no está limitado a un proceso ni a un asiento.

## Activación manual por un administrador

1. Si el grupo no existe, crearlo: `groupadd --system blindtext`.
2. Añadir explícitamente el usuario previsto: `usermod -aG blindtext usuario`. Hace falta iniciar una sesión nueva para que tome el grupo.
3. Instalar este archivo como `/etc/udev/rules.d/90-blindtext-input.rules`.
4. Validar antes de recargar: `udevadm verify /etc/udev/rules.d/90-blindtext-input.rules`.
5. Recargar reglas: `udevadm control --reload-rules`.
6. Para comprobar o aplicar la regla, seleccionar y tratar solo nodos de prueba propios. No ejecutar un `trigger` para todos los dispositivos ni actuar sobre un teclado activo sin coordinarlo.

No hace falta cargar `uinput` a mano ni en cada arranque: la regla también da permiso sobre el nodo fijo `/dev/uinput`, y el núcleo carga el módulo cuando el lector lo abre.

## Validación y retirada

La verificación sintáctica no demuestra qué dispositivos quedan clasificados. `udevadm test --action=add` y `--action=change` permiten simular la evaluación sobre rutas sysfs seleccionadas. La prueba en la VM con udev 257 usa dos nodos virtuales propios y un namespace de montajes privado: doce simulaciones con y sin regla comprueban clasificación, exclusión del ratón y asignaciones finales de grupo/modo para add/change. Esto acredita la resolución de la regla, no su aplicación por udevd ni el acceso efectivo. La regla no se instaló en la sesión real; la metadata y los atributos de /dev/uinput permanecieron iguales. Registro en docs/revisiones/2026-11-12-estado-permisos/. Los modos declarados tampoco eliminan por sí mismos ACL preexistentes.

Para retirar la regla, eliminar manualmente `/etc/udev/rules.d/90-blindtext-input.rules` y ejecutar `udevadm control --reload-rules`. La retirada no elimina el grupo ni quita usuarios automáticamente. Los permisos ya asignados a nodos existentes no necesariamente cambian al recargar; los descriptores abiertos tampoco pierden acceso por cambiar permisos. Coordinar la restauración o el siguiente evento solo para nodos seleccionados.
