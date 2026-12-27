# Anillo PCM de Daniela por cuadros

El candidato `a36c445` publica bloques de 256 muestras en el anillo
SPSC existente. Conserva su capacidad de 65.536 muestras, contando
también lo que queda por entregar de un bloque leído a medias.
Cada bloque lleva una generación. Tras un corte se descarta incluso
un bloque de la frase anterior que llegue durante el vaciado.
El inicio de una orden se observa al copiar sus primeras muestras
vigentes desde el anillo.

El productor se despierta al liberar espacio si había anunciado una
espera. El reintento de 1 ms sigue cubriendo carreras y descartes
tardíos. Para publicar se necesita espacio para un cuadro entero.
El aviso hacia Decir todo sigue siendo booleano y la entrega posterior
al flujo de audio conserva sus propios límites.

## Comparación en el monitor

VM Debian 13 con cuatro vCPU, cuota de CPU de dos y afinidad de
Proxmox 0–7 en los núcleos de rendimiento del i5-1240P. Rust 1.100.0,
PipeWire 1.6.11 y ONNX Runtime 1.31.1. Dos binarios release del mismo
árbol de 1.02.43. El candidato llevaba `c64d0f0` y `a36c445`.
Se corrieron, en orden, base, candidato, candidato y base. Cada
proceso aportó ocho focos separados por 3,8 s.

- Base. 16/16 focos válidos con cotejo PCM. p50 de 84,938 ms y p95
  de 100,990 ms. Las subcorridas por serie fueron 137 y 141, con 8
  y 13 callbacks tardíos.
- Candidato. 16/16 focos válidos con cotejo PCM. p50 de 84,925 ms y
  p95 de 95,409 ms. Las subcorridas fueron 142 y 140, con 13 y 21
  callbacks tardíos.

Las medianas fueron próximas. Las subcorridas continuaron en ambas
condiciones y hubo más callbacks tardíos en las series del candidato.
La muestra es pequeña. Se conserva como control de latencia de foco y
queda por medir corte, eco y salida física.

CSV por foco.
Anclaje y cotejo.
Huella de binarios.
Huella de los PCM.

La VM conserva las capturas originales en
`/home/blindtext/blindtext-1126-pcm.OYfKAsvT`. Para repetir el
análisis desde ese directorio, usar el
[analizador de foco](../2026-11-23-foco-externo-daniela/f12-040-foco-externo.py)
con `--eventos 8` y los nombres `foco-base-1 foco-pcm-1 foco-pcm-2 foco-base-2`.

## Corte y eco con los mismos binarios

Se hicieron dos series por binario de cada escenario, con orden
alternado. Se cotejaron los 48 cortes con sus marcas de callback.
Los p50 por corrida fueron 7,64–9,68 ms en la base y 7,69–10,62 ms
en el candidato. Los p95 estuvieron entre 18,59 y 21,10 ms.

A 12 teclas por segundo llegaron a tiempo 3/22 ecos en la base y
1/22 en el candidato. En ambos hubo cinco marcas de primer callback
en 24 teclas confirmadas. Esta muestra pequeña deja el eco rápido
como defecto abierto y requiere más series para cuantificar la
diferencia. Las cifras corresponden a marcas internas.

Resumen por serie.
Las capturas y el guion quedan en
`/home/blindtext/blindtext-1126-pcm-corte-eco.CqSCrHW9`.
Se retiraron las copias de ambos binarios.
