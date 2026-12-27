# 0106. `zbus` como oráculo de pruebas, sin runtime

Fecha: 2026-12-14. Estado: vigente.

## Contexto

La decisión d03 pide comparar el cable propio contra `zbus` con
mensajes reales grabados (`f02.029`) y con un banco (`f02.032`). Con
sus funciones por omisión, `zbus` trae `async-io` o `tokio`, que
`deny.toml` prohíbe por la decisión d02.

## Decisión

`infrastructure_dbus` suma `zbus` 6.6 solo como dependencia de pruebas,
sin las funciones por omisión y con `default-rt`: el formato del cable,
`Message::from_parts` y conexiones sobre `zruntime`, el runtime de un
solo hilo del propio zbus, para el banco de `f02.032`. `cargo tree` no
muestra `async-io`, `tokio`, `smol` ni `async-std`, y `cargo deny check`
pasa. El binario del lector no la usa, así que d02 sigue vigente para
el lector.

Suma unos treinta crates al `Cargo.lock`, todos de pruebas. Entre ellos están
`zbus_macros`, `uuid`, `futures-util` y `wasm-bindgen`, que `uuid` trae
para destinos web y no se compila en Linux.

## Comprobación

`crates/infrastructure_dbus/tests/zbus_differential.rs` y
`ping_round_trips_against_zbus` en `real_bus.rs`.
Diferencial y
[banco](../mediciones/2026-12-14-zbus-round-trips/README.md).
