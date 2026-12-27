# 0068: el Insert del teclado numérico no se pide como modificador

Reemplazada por la [decisión 0111](0111-hold-reader-key-with-full-grab.md) el 2026-12-22.

Fecha: 2026-11-21. Revierte la parte activa de f08.016 (1.02.27).

## Problema

Con blindtext 1.02.31 instalado en una PC real (Debian 13, GNOME 48.7, teclado físico), ninguna tecla llegaba a las aplicaciones mientras el lector corría; al matarlo, el teclado volvía. En la VM las pruebas pasaban porque el teclado virtual de mutter (RemoteDesktop, por keysym) entra por otro camino.

## Medición

En la misma PC, con un teclado virtual por `uinput` (el camino de un teclado físico) escribiendo en una terminal:

- blindtext detenido: las letras llegan.
- blindtext 1.02.31 con `tecla-lector` en `insert` (modificadores Insert y `KP_Insert`): no llega ninguna.
- blindtext 1.02.31 con `tecla-lector` en `bloqueo-mayusculas` (modificador Caps_Lock): llegan.
- blindtext 1.02.26 (solo Insert, antes de f08.016): llegan.

El teclado virtual de la prueba no tiene ni Insert ni teclado numérico: no es una tecla trabada, es la lista de modificadores. Con `KP_Insert` (0xFF9E) en la lista de `SetKeyGrabs`, GNOME 48 se queda con todas las teclas del teclado físico.

## Decisión

- `preparar_tecla_del_lector` nunca pide `KP_Insert`. Insert y Bloq Mayús siguen como antes.
- Prueba de regresión: ninguna preferencia de `tecla-lector` pide `KP_Insert`.
- f08.016 vuelve a estar abierto: hace falta entender por qué mutter bloquea (probablemente no encuentra un código de tecla para ese símbolo en el mapa del teclado físico) antes de volver a sumarlo, y probarlo con un teclado por `uinput`, no solo con el de la VM.

## Lección

Toda prueba que toque la entrada de teclado tiene que hacerse también con un teclado por `uinput` o físico. El teclado virtual de RemoteDesktop no recorre el mismo camino de mutter.
