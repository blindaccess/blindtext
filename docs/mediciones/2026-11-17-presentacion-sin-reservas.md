# Presentación de foco sin reservas: medición con el contador (f11.031)

Fecha: 2026-11-17. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release compilado con `--features contar-reservas`, que instala el asignador contador como `#[global_allocator]`. Aplicación GTK4 de prueba y el guion de siempre: `scripts/pruebas-hablar-foco.sh --eventos 200`.

## Qué se midió

- Envoltorio por foco: desde que la tanda trae el evento hasta que `voz.decir` vuelve, más el tramo del segundo tiempo hasta que `voz.continuar` vuelve. Incluye la lectura de la tanda, la aplicación de eventos al espejo, la búsqueda del foco, la decisión, el lote de foco, la escritura de la frase en el búfer fijo y la orden al motor.
- Textos de tamaño fijo: `TextoFijo` para la frase, el nombre del bus y la ruta; `SegmentosPresentacion` para el segundo tiempo; las cadenas salen prestadas de `mensajes` y del espejo.
- Lote de foco reutilizado: el almacenamiento del lote (tareas, consultas, destinos, pedidos, identificadores en vuelo y los textos de bus y ruta) vive en `LoteFoco` y se reinicia con `ServicioEspejo::reiniciar_lote_foco`; el lazo guarda el lote cerrado y lo vuelve a usar en el foco siguiente.

## Resultado

Línea del informe de la corrida limpia (216 focos, 200 eventos):

`reservas_foco: focos_medidos=216 focos_con_reservas=2 maximo_reservas_foco=1`

En régimen estable da **cero**: las dos reservas son de calentamiento, una por foco, en los primeros focos. Las corridas instrumentadas (compilación temporal con un aviso por foco, que no queda en la rama) muestran que se juntan en el primer foco (`n=1`, una o dos reservas según la corrida): ahí se llenan por única vez la lista de identificadores en vuelo del primer lote y el borrador de respuestas del servicio. Del segundo foco en adelante, cero.

## El tramo del lote, antes y después

Desglose de las 6 a 17 reservas por foco de `avanzar_lote_foco` en la versión anterior (compilación instrumentada, 36 focos):

- `planificar_ronda`: 6 a 13 reservas por foco, casi todas por los `to_owned()` de bus y ruta en cada nivel de la subida por los padres, más el `Vec<Tarea>` y el `Vec<Consulta>` de cada tarea.
- `abrir_ronda`: 1 por los destinos y 1 por `pedidos_de` de la ronda que se abre.
- `iniciar_lote` (sesión): 1 por la lista de identificadores en vuelo, que nacía con lugar para 16 y crecía hasta los pedidos de la ronda.
- `avanzar_ronda`: 1 por cada vuelta, por el `Vec` de `pedidos_de` que se armaba de nuevo; `continuar_lote` y `recoger_lote` no reservaban.
- `iniciar_lote_foco`: 3, por `bus.to_owned()` dos veces y `ruta.to_owned()` una.

Después del cambio:

- `planificar_ronda` escribe en las tareas del lote (textos en `TextoFijo`, consultas en un arreglo de siete) y no copia bus ni ruta: 0.
- Los destinos y los pedidos se arman en arreglos fijos del lote (`[PedidoLote; 56]` con un pedido vacío constante para inicializar, sin reservar): 0.
- `LoteEnVuelo` se reinicia con `reiniciar` y conserva su lista de identificadores; el lote se reutiliza con `reiniciar_lote_foco`: 0 desde el segundo foco.

## Latencias: antes y después

De evento de foco a primer cuadro audible (`punta_a_punta` de `diagnostico latencia`), en la VM:

- Antes: p50 14,844 ms, p95 24,803 ms, p99 25,553 ms.
- Después: p50 15,293 ms, p95 25,057 ms, p99 25,536 ms.

La diferencia de 0,45 ms en el p50 no está en el camino del lazo: los tramos propios quedan iguales (`evento_recibido` a `foco_resuelto` 13,28 µs contra 13,26 µs; `foco_resuelto` a `orden_a_voz` 1,6 µs contra 1,7 µs; `orden_a_voz` a primer pcm 144,7 µs contra 151,6 µs), y la diferencia aparece en `primer_pcm_escrito` a `primer_cuadro_entregado` (10,73 ms contra 10,33 ms), que es la espera del búfer del grafo de audio y varía entre corridas. No hay regresión atribuible al cambio.

## Pruebas

- `crates/infraestructura_atspi/tests/reservas_lote.rs`: contra un `dbus-daemon` privado (que contesta los pedidos AT-SPI con errores rápidos), hace un primer lote y tres lotes más reutilizando el mismo `LoteFoco`; con el asignador contador como asignador global, los tres lotes medidos dan **0 reservas**.
- `crates/pruebas_extremo_a_extremo/tests/reservas_presentacion.rs`: segmentos, frase y continuación con nombre largo multibyte y todos los estados, sin bus real: **0 reservas**.
- Las pruebas existentes del lote siguen pasando, incluidas las de `dbus-daemon` privado (`sesion_lote.rs`).

## Límites

- El contador mide el hilo del lazo; el trabajador de espeak y el callback de audio reservan en otros hilos y no entran en la cuenta.
- El desglose se hizo con compilaciones temporales instrumentadas que no quedan en la rama.
- Los 216 focos incluyen cambios que la aplicación mueve durante la apertura y el cierre.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM: `CARGO_BUILD_JOBS=2 cargo build --release -p arranque --features contar-reservas --bin blindtext` con `flock ~/verificar.cerrojo` y `nice -n 19`.
2. `scripts/pruebas-hablar-foco.sh --eventos 200 --binario target/release/blindtext --salida SALIDA`.
3. La línea `reservas_foco:` queda en SALIDA; los percentiles, con `target/release/blindtext diagnostico latencia SALIDA`.
