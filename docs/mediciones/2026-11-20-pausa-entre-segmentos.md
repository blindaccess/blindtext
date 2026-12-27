# Pausa máxima entre segmentos de una presentación (f10.021)

Fecha: 2026-11-20 (hora de la VM: 18 de noviembre). Medido en la VM de pruebas (Debian 13, i5-1240P, 4 vCPU) con binarios release de la rama de trabajo sobre 1.02.21, espeak-ng es-419 a 22.050 Hz, GNOME Shell headless y PipeWire con sumidero nulo. Mecanismo y justificación en `docs/decisiones/0059-pausa-maxima-entre-segmentos.md`. Datos crudos en `2026-11-20-pausa-entre-segmentos/`.

## Resumen

- Dentro de las presentaciones reales hay 12 pausas de cláusula de 120 a 349 ms de ceros exactos (mediana unos 175 ms; las de coma, de 120 a 198 ms, y las de punto entre ancestros, de 312 a 349 ms). Con `--pausa-maxima-ms N` todas pasan a exactamente N ms; ninguna otra corrida cambia, salvo con 40 ms (ver límites).
- Con N = 80, esas 12 pausas pasan de 2.478 ms en total a 960 ms; el guion completo (diez órdenes) se acorta 1,53 s.
- La latencia del primer cuadro no empeora: p50 de evento a primer cuadro audible de 15,0 ms (natural, cuatro series) contra 14,6 ms (con 80 ms, tres series), dentro del ruido de la VM.
- El valor por omisión sigue siendo sin máximo. Falta la elección del usuario de oído (WAV en `~/Downloads/blindtext-pausas/`).

## Método

- **Pausas internas.** `grabar_recorte_wav --guion [--pausa-maxima-ms N]` pasa cinco presentaciones reales (casilla, elemento de lista con posición, campo de texto, botón, ventana con ancestros; primera parte y continuación como dos órdenes) por `Espeak::sintetizar`, el mismo camino de voz del producto, y por orden imprime las corridas de ceros exactos de 10 muestras o más que están entre la primera y la última muestra con señal. Una corrida por valor (natural, 40, 80, 120, 160), un proceso por corrida porque espeak admite un motor por proceso. El mismo ejemplo graba el WAV de cada valor.
- **Latencia.** `scripts/pruebas-hablar-foco.sh --eventos 40` con el binario release, alternando natural y `--pausa-maxima-ms 80` (cuatro rondas a, b, c, d), y `blindtext diagnostico latencia` sobre cada salida. Una serie (80 ms, ronda a) falló por un error de mutter al crear la sesión de teclado virtual y se descartó; quedaron cuatro series naturales y tres con 80 ms. Reservas: el camino rápido solo suma un contador y una comparación por muestra, sin memoria nueva; no se corrió el contador de reservas del lector (`--features contar-reservas`): queda sin medir, aunque el cambio no declara memoria nueva. Las 102 pruebas de `infraestructura_voz` pasan en la VM.

## Resultados: pausas internas (ms)

Corridas de ceros exactos de 10 muestras o más por orden. Las 12 pausas de cláusula, en orden de aparición, con la pausa natural y con cada máximo:

- Natural: 188, 339, 149, 198, 149, 120, 162, 162, 312, 162, 349, 188 (suman 2.478; mínima 120, máxima 349).
- Máximo 160: 160, 160, 149, 160, 149, 120, 160, 160, 160, 160, 160, 160 (suman 1.858). Las de 149 y 120 ya estaban por debajo y no se tocan.
- Máximo 120: 120 en las 12 salvo la de 120 que queda igual (suman 1.440).
- Máximo 80: 80 en las 12 (suman 960).
- Máximo 40: 40 en las 12 (suman 480).

Las pausas cortas (entre palabras y cierres de oclusivas) no cambian con 80, 120 ni 160: 2, 8, 11, 13, 18, 20, 38 ms y las de 48 y 55 ms (esta última, el cierre de «Aceptar»), idénticas a la natural. Con 40 ms cambian solo las de 48 ms, que pasan a 40 (dos en el guion, en «uno de tres» y «Nombre, campo de texto»), y la de 55 ms de «Aceptar», que también queda en 40. Las de 38 ms o menos no se tocan: por eso el mínimo útil son 40 ms.

Duración total de lo grabado (muestras a 22.050 Hz; incluye cinco segundos de silencio entre presentaciones, igual en todos): natural 507.037 (23,0 s), 160 ms 493.177 (−0,63 s), 120 ms 483.895 (−1,05 s), 80 ms 473.311 (−1,53 s), 40 ms 461.999 (−2,04 s).

El audio no cambia en nada más: las muestras con señal salen idénticas (los WAV difieren solo en los ceros recortados).

## Resultados: latencia de evento a primer cuadro audible

p50 y p95, en milisegundos, por serie (`latencia-ab.txt`):

- Natural: a 14,74 y 25,66; b 15,56 y 25,74; c 15,50 y 25,47; d 15,04 y 24,17. Mediana de los p50: 15,3.
- Máximo 80: b 14,87 y 24,92; c 13,34 y 21,87; d 15,52 y 25,23. Mediana de los p50: 14,9.

El máximo actúa solo sobre ceros que siguen a una muestra con señal, así que no toca el primer cuadro de una orden. La diferencia está dentro del ruido entre series. Efecto lateral esperado y visto: la síntesis de una orden termina antes porque se escriben menos ceros (de `voz_primer_pcm` a `voz_fin`, p50 de unos 365 ms natural a unos 286 ms con 80), sin otro costo.

## Límites

- Solo audio de espeak es-419 a 22.050 Hz y cinco presentaciones. Otra voz o frecuencia puede tener pausas de otro largo; la opción es en milisegundos y se convierte a muestras con la frecuencia del motor.
- Un máximo de 40 ms alcanza también algunas pausas entre palabras de 48 y 55 ms. Por eso no se permite menos de 10 ms y se recomienda empezar por 80.
- No se midió el hueco de entrega entre las dos partes de un foco (el que dejó la nota de f10.020): el máximo no lo mueve porque no es una pausa de cláusula del motor.
- Nadie escuchó todavía los WAV.
- Pendiente de elección del usuario: el valor por omisión (hoy, sin máximo).

## Reproducción

1. `scripts/vm.sh sincronizar`; en la VM, dentro de `flock ~/verificar.cerrojo nice -n 19`, `cargo build --release -p arranque --bin blindtext -p pruebas_extremo_a_extremo --example grabar_recorte_wav`.
2. `target/release/examples/grabar_recorte_wav --guion SALIDA.wav [--pausa-maxima-ms N]`.
3. `scripts/pruebas-hablar-foco.sh --eventos 40 --binario target/release/blindtext --salida X --opciones "--pausa-maxima-ms 80"` y `target/release/blindtext diagnostico latencia X`.
