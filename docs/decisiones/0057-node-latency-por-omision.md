# 0057: `node.latency` por omisión, 256 cuadros a 48 kHz

Escala: f09.037, sobre `crates/arranque/src/lector/montaje.rs` (el lector y `diagnostico hablar-foco` usan el mismo valor) y `scripts/pruebas-hablar-foco.sh`. Medición en `docs/mediciones/2026-11-19-node-latency.md`.

## Problema

El valor por omisión era 128 cuadros contados a la frecuencia del flujo de voz (128/22050). PipeWire lo lleva al grafo (48 kHz) y da un ciclo de 256 cuadros, pero el pedido cambiaba con la frecuencia de la voz y no había una medición de cuánto bajar sin cortes.

## Decisión

1. El valor por omisión son 256 cuadros a la frecuencia del grafo (`256/48000`, 5,3 ms), una sola constante (`LATENCIA_CUADROS` y `FRECUENCIA_DEL_GRAFO` en `montaje.rs`) para el lector y el diagnóstico. Con `--latencia` sin `--latencia-base` se sigue contando a la frecuencia del flujo, como antes. Con una voz de 22,05 kHz el grafo obtenido es el mismo que antes (`size` 118).
2. Criterio: la cifra más baja con cero subcorridas y cero callbacks tardíos en diez minutos. Sin carga, 256 lo cumple y 128 no (un tardío); 64 y 32 tienen cortes ya en 60 focos. Bajo carga sintética de CPU en la VM, sin tiempo real, ningún valor lo cumple (ni 1024 con cuatro bucles); con dos bucles, 256 es el que menos tardíos tiene entre los medidos.
3. No se baja más. De 256 a 128 el primer cuadro audible mejora 0,9 ms de mediana a costa de cortes, y de 256 a 1024 se pierden 9 ms.
4. El lector no toca el grafo de PipeWire del usuario. Si el mínimo del sistema es mayor que 256 (como en una VM, que lo fija en 1024), el usuario lo baja en su configuración; el detalle está en la medición.

## Descartado

- 128, 64 y 32: cortes sin carga.
- Fijar `clock.force-quantum` o `min-quantum` desde el lector: cambia el grafo de todos los programas de audio, no es del lector.
- Subir a 512 o 1024 para aguantar carga: con la CPU saturada siguen cortando (188 y 133 subcorridas en diez minutos) y duplican o cuadruplican la espera.

## Límites

VM con sumidero nulo, sin audio escuchado ni tiempo real. Con una placa real y el hilo de audio de PipeWire en tiempo real las cifras bajo carga pueden ser otras. Queda pendiente repetirlo en hardware real.

## Revertir

`--latencia 128 --latencia-base 22050` reproduce el valor anterior. Para quitarlo del código, volver `LATENCIA_CUADROS` a 128 y hacer que `latencia_pedida` no fije la base.
