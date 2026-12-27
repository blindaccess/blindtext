# 0104. Búfer de `GetItems` a 1 MiB

Fecha: 2026-12-12. Estado: vigente. Pedido del usuario.

## Contexto

Cada pedido de la sesión del bus de accesibilidad usa un búfer de
`BYTES_MESSAGE_SESSION` (`crates/infrastructure_atspi/src/session.rs`).
Valía 512 KiB. La sonda de `GetItems`
midió 843 372 bytes en LibreOffice Writer con un documento vacío, y unos
450 KB en gnome-shell. Writer no entraba y caía en el camino de d27:
quedaba registrado sin caché y se completaba con el lote de foco.

## Decisión

El búfer pasa a 1 MiB. Una aserción en compilación exige que cubra lo
medido en Writer con un octavo de margen.

## Comprobación

Con el búfer nuevo, `scripts/atspi-tree-tests.sh` con Writer abierto
cargó su caché entero: 2364 elementos, 842 988 bytes en 85 ms, y el
espejo quedó con 2374 objetos, sin respuestas excedidas.
Registro.

## Costo

La sesión reserva un búfer por pedido en vuelo (16), más salida y
recepción: la memoria fija pasa de unos 9,5 MiB a unos 19 MiB. La
conexión directa a cada aplicación sigue con 64 KiB.

## Lo que no cambia

d27 sigue vigente: si una respuesta no entra (Firefox 153.6 llegó a 14 MB
con una página enorme), la aplicación queda registrada sin caché.

Pasaron las ocho compuertas en Debian sobre `701a724d`.
Manifiesto.
