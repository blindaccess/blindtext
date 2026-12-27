# 0105. El lazo del bus lee el socket hasta `EAGAIN`

Fecha: 2026-12-14. Estado: vigente.

## Contexto

El lazo hacía una sola lectura por cada aviso de `epoll`. Una tormenta
más grande que el búfer de recepción costaba una vuelta entera por
lectura: plazos, órdenes, salida, guardia y otra llamada a `epoll_wait`.
Con 1.000 señales encoladas y 4 KiB de recepción fueron 26 vueltas.

## Decisión

Cada despertar del socket lee y despacha hasta que el socket responde
`EAGAIN`, con un tope de 64 lecturas para no dejar sin atender las
órdenes y los plazos ante una inundación continua. Desde la decisión
0107, cada respuesta se avisa en cuanto se despacha. La lectura está en
`crates/infrastructure_dbus/src/event_loop/socket_drain.rs`.

## Comprobación

Las pruebas `queued_storm_is_delivered_in_one_wakeup` y
`live_storm_delivers_many_signals_per_wakeup` de `local_loop.rs`.
[Medición](../mediciones/2026-12-14-socket-drain/README.md).
