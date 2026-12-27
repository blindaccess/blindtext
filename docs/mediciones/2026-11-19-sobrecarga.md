# Degradación bajo sobrecarga (f11.034)

Fecha: 2026-11-19. Estado: la sobrecarga se provocó de verdad en la VM y la degradación se comprobó con datos; salió un defecto (un foco con el primer tiempo vacío quedaba mudo) y está corregido. Decisión: `docs/decisiones/0054-degradacion-por-sobrecarga.md`.

## Cómo se provocó

- VM 201, binario `target/debug`, banco sintético (`scripts/banco-sintetico.sh`: bus privado, aplicación falsa, PipeWire con sumidero nulo). Guion nuevo: `scripts/pruebas-sobrecarga.sh`, que corre los casos de abajo y falla si algo no se cumple.
- Atraso real: `--detener-nucleo-ms 400` duerme el hilo del núcleo (la pausa de f08.050) mientras el lazo del bus sigue recibiendo y sellando la hora de cada evento. El atraso no se simula: es la diferencia, medida por el propio lector, entre la hora de recepción del bus y la hora en que el núcleo procesa (línea `despertar_bus`). Con eventos cada 150 ms, el foco que llega a la salida de la pausa lleva unos 97 a 99 ms de atraso, por encima del umbral de 50 ms.
- Carga de CPU: con `--carga 3` el guion fija tres bucles de CPU al procesador 3, el del núcleo. No logró atrasar al núcleo (ver límites).

## Cifras (VM, depuración)

- Sin sobrecarga, espejo frío, 40 focos a 10 por segundo: atraso del núcleo 0,1 ms de media y 0,2 ms de máximo, `descartes_sobrecarga=0`, 40 de 40 focos dichos, 40 segundos tiempos dichos, latencia de evento a primer cuadro audible 16,1 a 17,2 ms de media.
- Núcleo detenido 400 ms, espejo caliente (el primer tiempo trae nombre y rol), 40 eventos cada 150 ms: 39 focos (un evento quedó reemplazado en la misma tanda), un foco con atraso de 97,5 a 99,1 ms, `descartes_sobrecarga=1`, 39 de 39 focos dichos y el último dicho. Latencia de evento a primer cuadro audible: el foco atrasado 12,4 ms (una sola muestra, medida desde que se procesó), los 37 normales 15,2 a 16,1 ms de media. El foco que se dice no empeora por el segundo tiempo descartado: su primer tiempo salió en 12 a 13 ms, como cualquier otro. El atraso de 97 ms es previo a la decisión y no lo causa ni lo agrava el descarte.
- Último foco atrasado con el primer tiempo vacío (espejo frío, 3 eventos cada 150 ms, núcleo detenido 400 ms), antes del arreglo: `focos=2 dichos=0`, ningún último dicho y `descartes_sobrecarga=1`. El segundo tiempo es el único anuncio del foco y se descartó, así que el último foco quedó mudo. Después del arreglo: `focos=2 dichos=1 ultimo_dicho=2 segundos_dichos=1 descartes_sobrecarga=0`, primer cuadro audible a 11,8 a 12,7 ms de procesado.
- Sin sobrecarga el comportamiento no cambia: el contador queda en cero y la serie normal da las mismas latencias de antes (16 a 17 ms de media, p95 de 25,5 ms).

## Defecto encontrado y corregido

El segundo tiempo se descartaba por sobrecarga aunque el primero hubiera salido vacío (el espejo no conocía el objeto todavía). Entonces el foco no se decía en absoluto, y si era el último, quedaba mudo, contra f11.030. Ahora `omitir_segundo_tiempo` (`crates/arranque/src/lector/sobrecarga.rs`) omite el segundo tiempo solo si hay sobrecarga y el primero dijo algo. Pruebas: tres unitarias de esa función y el caso 3 de `scripts/pruebas-sobrecarga.sh`, que con el binario anterior falla con «el último foco atrasado quedó mudo».

## Umbral

No se cambia. Los atrasos medidos fueron de 0,1 a 0,2 ms sin sobrecarga y de 97 a 99 ms con el núcleo detenido: no hay valores entre uno y otro que pidan mover el umbral de 50 ms. Hacen falta datos con carga real para tocarlo.

## Límites

- El atraso se mide sobre el evento de foco más nuevo de la tanda. Si el núcleo estuvo detenido y se acumularon varios focos, los anteriores se reemplazan (el último foco gana) y el atraso que se mide es el del último, que puede ser mucho menor que lo que esperó el primero. Por eso la sobrecarga solo se dispara con eventos espaciados más de 50 ms; en una ráfaga muy densa tras una pausa, el atraso del último evento es pequeño. Es coherente con el objetivo (el foco que se dice es el reciente), pero no mide desde cuándo empezó el atraso.
- Tres bucles de CPU fijados al procesador del núcleo no lo atrasaron (atraso máximo 0,1 ms): el núcleo despierta y desaloja a los bucles en microsegundos. La única sobrecarga reproducible fue la pausa deliberada. No se midió contra una compilación simultánea ni con `stress-ng`.
- El contador `descartes_sobrecarga` cuenta la decisión de omitir el segundo tiempo, haya o no texto que decir (con el espejo caliente del banco no había: `segundos_dichos=0`). En una aplicación real el segundo tiempo trae posición y estados.
- Una sola muestra de foco atrasado por corrida: las cifras de latencia del foco atrasado son una comprobación, no un percentil. Depuración, sumidero nulo, sin oído.
