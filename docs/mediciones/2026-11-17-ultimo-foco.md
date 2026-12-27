# Presentación en dos tiempos y último foco (f06.033, f11.030)

Fecha: 2026-11-17. Estado: banco sintético con 30 focos por segundo en verde; la medición del primer audio con espejo frío y caliente da cifras comparables. Falta oído real, aplicaciones reales y una corrida en `release`. Diseño en `docs/decisiones/0053-lote-de-foco-asincrono.md`.

## Cómo se midió

- VM 201 (Debian, 4 vCPU compartidas), binario `target/debug` de la rama `deepseek` (f06.033 y f11.030), PipeWire privado con sumidero nulo, eSpeak NG y `scripts/banco-sintetico.sh` con su aplicación falsa. Sin escritorio y sin oído: el sumidero es nulo.
- El primer audio se midió con 60 eventos y la pausa de fábrica (400 ms ± 300 ms), en los escenarios `caliente` (el espejo conoce los objetos: el lote no hace viajes) y `frio` (el espejo no los conoce: el lote viaja al bus). Percentiles por rango más cercano de `blindtext diagnostico latencia`.
- La ráfaga usó `scripts/pruebas-ultimo-foco.sh --eventos 60` (33 ms entre focos, 30 por segundo) y variantes manuales con `--pausa-ms` de 5 y 1 ms, siempre en escenario `frio` para que cada lote haga viajes.

## Primer audio: el plazo del lote salió del camino

En microsegundos, 60 causas completas en caliente y 59 en frío (la aplicación falsa del escenario frío terminó una emisión menos; el banco lo informa y la serie se usa igual).

- Evento a foco resuelto: caliente p50 63, frío p50 52.
- Foco resuelto a orden a voz: caliente p50 7,6; frío p50 1414. Es el tramo que antes incluía el lote bloqueante de unos 5 ms; ahora en frío queda la cancelación de la voz anterior y la escritura de la orden, no la espera del bus.
- Orden a voz a primer PCM escrito: caliente p50 168; frío p50 148.
- Primer PCM a primer cuadro entregado: caliente p50 11.394; frío p50 11.229.
- Punta a punta hasta el primer cuadro audible: caliente p50 15.512, p95 24.887; frío p50 16.790, p95 25.622. La diferencia entre frío y caliente es de 1,3 ms en la mediana; antes, el lote bloqueante de un espejo frío sumaba su plazo entero antes del primer audio.

## 30 focos por segundo

`scripts/pruebas-ultimo-foco.sh --eventos 60` corre tres ritmos y comprueba `ultimo_dicho` en cada uno (el último foco de la ráfaga tiene su línea `dicho`).

- 30 por segundo, escenario caliente: `focos=60 dichos=60 audibles=60 ultimo_dicho=60 segundos_dichos=0 rechazos_cola=0 lotes_fallidos=0`. Una síntesis empezada por foco y ninguna más; el motor no rechazó nada.
- 200 por segundo, escenario frío: `focos=60 dichos=60 audibles=12 ultimo_dicho=60 segundos_dichos=60 rechazos_cola=0`. El primer tiempo queda vacío (el espejo no conoce nada) y el segundo dice nombre, rol y lo que trajo el lote; a este ritmo la cola del motor no se llena.
- 1000 por segundo, escenario frío: `focos=60 dichos=60 audibles=1 ultimo_dicho=60 rechazos_cola=0`.
- 120 eventos a 1 ms, escenario frío: `dichos=119 ultimo_dicho=120 lotes_cancelados=1`. Un lote fue cancelado por el foco siguiente y el último foco se dijo igual.
- 120 eventos sin pausa, escenario frío: `dichos=1 ultimo_dicho=120`. Solo se dijo el último foco: los anteriores quedaron reemplazados antes de que su lote terminara. Es el caso extremo de «el último foco gana».

El rechazo por cola llena que se había medido antes (37 frases a 200 por segundo, 120 eventos) no volvió a reproducirse con el diseño en dos tiempos: la presión sobre la cola del motor bajó. La garantía de que un rechazo no deja mudo al último foco está probada con unitarias de la máquina de reintento (`reintento.rs`), no con una corrida que vuelva a llenar la cola.

## Sobrecarga

En ninguna corrida del banco el atraso del lazo (recepción en el bus a proceso) pasó el umbral de 50 ms: `descartes_sobrecarga=0` en todos los ritmos. El umbral y la decisión están probados aparte (`sobrecarga.rs`) y la regla queda en la decisión 0054; falta una corrida con el núcleo realmente atrasado.

## Lo que no se midió

- Nadie oyó nada: el sumidero es nulo. Que un corte a 30 focos por segundo suene como cortes limpios y no como chasquidos queda para la prueba con auriculares.
- Aplicaciones reales, hardware real y binario `release`.
- El segundo tiempo en aplicaciones grandes: el banco usa botones con nombre y rol y sin descripción, así que el texto agregado es corto.
