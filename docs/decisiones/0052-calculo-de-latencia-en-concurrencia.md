# 0052: el cálculo de percentiles y etapas vive en `concurrencia`

Escala: f01.028 (`blindtext diagnostico latencia`), sobre `concurrencia`, `banco_latencia` y `arranque`. Prueba de capas: `crates/pruebas_arquitectura/src/capas.rs`.

Problema: `arranque` imprime las marcas crudas de `hablar-foco`, pero los percentiles y las duraciones por etapa los calculaba `banco_latencia`, y `arranque` no puede depender de él (la capa `banco_latencia` solo nombra `concurrencia` y `ffi_linux`, y nadie de producción nombra a `banco_latencia`). Para ver una cifra había que correr un ejemplo de otro crate. Debilitar la regla de capas no era una opción.

Decisión: el cálculo puro pasa al módulo `concurrencia::latencia` (`percentiles` y `etapas`), junto a `Marca` y al anillo de marcas, que son su entrada. `banco_latencia` lo reexporta (`pub use concurrencia::latencia::{etapas, percentiles}`) y sus ejemplos de medición siguen funcionando sin cambios. `arranque` lo usa directamente para el comando nuevo. No hay copia: el código se movió con `git mv` y sus pruebas se movieron con él.

Por qué ahí y no en otro lado:

- `concurrencia` ya la pueden nombrar `arranque`, `banco_latencia` y la infraestructura, y no depende de nada propio. No hace falta tocar ninguna flecha de la prueba de capas.
- La alternativa era `aplicacion` (que ya tiene `RegistroLatencia`, el puerto de escritura de marcas). Obligaba a que `banco_latencia` dependiera de `aplicacion`, o sea a ensanchar el permiso de una capa de medición. Los percentiles tampoco son un caso de uso ni un puerto.
- `dominio` no sirve: modela lo que el usuario percibe del escritorio, no mediciones del propio lector.
- El módulo es seguro: lleva `#![forbid(unsafe_code)]` aunque la raíz de `concurrencia` permita `unsafe` para los anillos. No usa relojes ni entrada o salida, así que no entra en el camino rápido.

Lo que queda en `arranque` es lo propio de un comando: leer las marcas en texto o en json (`diagnostico/latencia/lectura.rs`), escribir una línea por tramo (`informe.rs`) y los textos en `mensajes::latencia`. El ejemplo `resumir_marcas`, que hacía lo mismo con otro lector de texto, se retiró para no tener dos lectores del mismo formato.

Consecuencias:

- `blindtext diagnostico latencia [ARCHIVO] [--json]` lee un archivo o la entrada estándar, funciona en cualquier sistema (no toca el bus ni el audio) y falla si no hay marcas o si ninguna causa llegó a todas las etapas.
- Las duraciones se escriben en nanosegundos (`p50_ns`, `p95_ns`, `p99_ns`, `maximo_ns`), como las marcas crudas, para que la compuerta de latencia (f01.031) compare números exactos.
- El esquema son las etapas que aparecen en las marcas leídas. Si una etapa falta en toda la entrada (por ejemplo, el callback de audio nunca marcó), el comando no la echa de menos: la compuerta debe comprobar las etapas esperadas por su cuenta.
- No se integró el resumen dentro de `hablar-foco`: haría que el hilo de cierre acumulara las marcas en memoria antes de imprimirlas. La entrada por archivo o entrada estándar cubre el uso.

Revertir: volver a mover `latencia/` a `banco_latencia/src` y restaurar `examples/resumir_marcas.rs`; el comando de `arranque` dejaría de compilar y habría que quitarlo.
