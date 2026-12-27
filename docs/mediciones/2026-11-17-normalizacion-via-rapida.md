# Vía rápida de normalización: costo por llamada (f11.032)

Fecha: 2026-11-17. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU), con el ejemplo `medir_normalizacion` compilado en release. El presupuesto de la etapa E4 es de 0,2 ms (200 µs) por llamada, según `docs/plan/latencia.md`.

## Qué se midió

- `crates/mensajes/examples/medir_normalizacion.rs`: 20 000 llamadas a `normalizar` por caso, sobre un `String` de destino reusado con capacidad reservada antes de medir, sin reservar en el recorrido.
- Percentiles por llamada en microsegundos, por rango más cercano, igual que los resúmenes de latencia del proyecto.
- Casos:
  - (a) frase de foco simple de 41 caracteres: «Guardar como botón los cambios pendientes», vía rápida.
  - (b) texto simple de 285 caracteres con tildes y ñ, vía rápida.
  - (c) frase de 75 caracteres con números, fecha y abreviatura: vía completa por contenido.
  - (d) el mismo texto de (b) con un diccionario de una entrada que no coincide: vía completa forzada.

## Resultados (VM, release)

- (a) vía rápida, 41 caracteres: p50 0,167 µs, p95 0,182 µs, p99 0,186 µs.
- (b) vía rápida, 285 caracteres: p50 1,094 µs, p95 1,315 µs, p99 1,411 µs.
- (c) vía completa por contenido, 75 caracteres: p50 1,471 µs, p95 1,495 µs, p99 1,863 µs.
- (d) vía completa forzada, 285 caracteres: p50 5,765 µs, p95 5,887 µs, p99 6,871 µs.

## Conclusión

Los cuatro casos entran en el presupuesto E4 de 0,2 ms, con dos órdenes de magnitud de margen en la vía rápida y uno en la completa. La vía rápida de un texto de 300 caracteres cuesta unas 1,1 µs de mediana (unas cinco veces menos que la completa sobre el mismo texto) y no reserva: es una copia del texto a la salida. La completa de la frase con números, fecha y abreviatura ronda 1,5 µs. La detección consulta por carácter las tablas de candidatos a emoji; sin esa consulta la vía rápida bajaba a 0,7 µs en el texto de 300, pero dejaba pasar letras encerradas como `🅰`, que la vía completa nombra.

## Límites

- Son cifras en proceso, con el `String` de destino ya reservado; no incluyen la reserva del búfer ni el copiado hacia la voz.
- La medición no aísla el ruido del sistema: con valores por debajo del microsegundo, un pico de planificación puede pesar más que el trabajo medido.
- Un solo equipo (la VM) y una sola compilación; no se comparó con la Mac ni con otro hardware.

## Reproducción

1. `scripts/vm.sh sincronizar` y compilar en la VM con `CARGO_BUILD_JOBS=2`, `nice -n 19` y `flock ~/verificar.cerrojo`.
2. `cargo run --release -p mensajes --example medir_normalizacion` en la VM.
