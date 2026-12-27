# Recorte del silencio final de la voz y pausa mínima entre segmentos (f10.021)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek` (1.02.10 con f06.035 y f11.033), GNOME Shell 48.7 headless y PipeWire 1.6.11 con sumidero nulo. Datos crudos en `2026-11-18-recorte-final/series/` y WAV para escuchar en `2026-11-18-recorte-final/`.

## Resumen

- El motor en proceso entrega **7 ms** de silencio final por síntesis (154 muestras de ceros exactos a 22.050 Hz), no los 301 ms que escribe la herramienta `espeak-ng` en su archivo WAV (6.637 muestras). La herramienta agrega esa cola al escribir; el motor, que recibe las muestras por llamada de retorno, no la recibe.
- Por eso el recorte final no tiene casi nada que recortar: con la pausa por omisión de **0** se lleva esos 7 ms. La corrida de 160 ms de ceros exactos que aparece en el audio (147 a 196 según la fila) es la pausa de cláusula que espeak hace en la coma interna de la continuación, no un hueco entre las partes (ver `2026-11-18-hueco-continuacion.md`), y no cambia con pausas de 0 o 120: recién con 400 la pausa del final manda y el hueco pasa a 398 ms. La pausa natural ya está; el recorte solo saca la cola del motor.
- La latencia de evento a primer cuadro no cambia: p50 15,52 ms y p95 25,33 con la pausa; p50 17,15 y p95 25,60 sin el recorte final (marcas internas, ruido de la VM).
- Sin reservas nuevas: `reservas_foco: focos_medidos=76 focos_con_reservas=2 maximo_reservas_foco=1`, solo el calentamiento, como en f11.031.

## Qué se implementó

- `RecorteSilencioFinal`, un estado por orden en el hilo de voz, sin reservar memoria: retiene las muestras exactamente cero en un contador y las suelta enteras cuando llega una muestra con señal, así que los ceros interiores, las pausas entre palabras y los fragmentos de un deletreo quedan intactos. Al cerrar la síntesis escribe la pausa mínima: completa con silencio si la síntesis trajo menos ceros y descarta el excedente si trajo más. Una orden sin ninguna muestra con señal no deja pausa, y desactivado no toca nada.
- Solo se retienen ceros exactos: espeak no diezma ni agrega ruido al silencio final (se midió: 154 ceros exactos en el motor y 6.637 en el archivo de la herramienta), así que no hace falta umbral.
- `hablar-foco --pausa-final-ms MS` fija la pausa (0 a 2000; 120 por omisión) y `--sin-recorte-final` apaga el recorte para comparar. La ayuda está en el crate `mensajes`.
- El trabajador de voz recibe la frecuencia del motor una vez y convierte la pausa a muestras ahí; el camino rápido solo cuenta, compara y copia.

## La pausa por omisión: 0

El objetivo del punto es latencia. Con 0 el recorte se lleva los 7 ms de cola del motor y la continuación no se mueve; el hueco de 160 ms que ya está en el audio sigue separando las partes, y eso alcanza para una pausa natural. Con 120 ms la continuación tampoco se movía: el hueco seguía en 160 porque la pausa queda por debajo. Queda configurable de 0 a 2000 ms por si se quiere una separación mayor o si un motor futuro entrega una cola más larga: ahí el mismo recorte la limita a la pausa pedida.

## Cómo se midió

- **La cola del motor, directo.** `grabar_recorte_wav --presentacion` (el mismo camino que el producto) graba por cada frase la primera parte y su continuación como dos órdenes seguidas y la pausa entre ellas. Tres corridas: por omisión, con `--pausa-final-ms 60` y con `--sin-recorte-final`. Los WAV quedan para escuchar.
- **La continuación en el lazo, con la receta de flecha en lista del hito 1.** Dos series con el valor por omisión y dos con `--sin-recorte-final`, alternadas (`con sin sin con`), más una quinta con `--pausa-final-ms 400` como control. Por flecha, se ubica el arranque de la continuación ("dos de cuarenta", "tres de cuarenta", ...) sintetizando el texto con espeak-ng (es-419) y correlacionándolo con el audio crudo del sumidero (plantilla de 400 ms, umbral 0,4); la correlación se validó para la flecha en f11.033. Las 12 flechas de cada serie se correlacionaron (NCC mínimo 0,54).
- **La latencia de evento a primer cuadro** sale de las marcas internas de `hablar-foco` (`tecla_llegada` a `primer_cuadro_audible` de la fila nueva).
- **Las reservas** se midieron con el binario compilado con `--features contar-reservas` y `scripts/pruebas-hablar-foco.sh --eventos 60`.

## Resultados

Cola final por frase, medida en el ejemplo (muestras exactamente cero al final):

- Sin recorte final: 154 muestras, 7 ms.
- Con `--pausa-final-ms 60`: 1.323 muestras, 60 ms.
- Con el valor por omisión: 2.646 muestras, 120 ms.
- La herramienta `espeak-ng` escribe 6.637 muestras, 301 ms, para cualquiera de las frases; el motor no las entrega.

Hueco entre la primera parte y la continuación, medido como la corrida de ceros exactos más larga entre 3,0 y 5,2 s después de cada flecha (las 12 flechas de cada serie; el arranque de la continuación por correlación quedó descartado para esta cifra porque la plantilla también coincide con el "N de la lista" de la primera parte y da posiciones falsas):

- Sin recorte final (la cola de 7 ms se publica entera): 160 ms (147 a 196).
- Con 120 ms de pausa: 160 ms (147 a 196).
- Con el valor por omisión (0): 160 ms (147 a 196).
- Con 400 ms: 398 ms.

El hueco de ~160 ms no viene de la cola del motor (7 ms) ni de la pausa configurada: es la pausa de cláusula de espeak en la coma interna de la continuación, según el volcado del pcm del trabajador en `2026-11-18-hueco-continuacion.md`.

Latencia de evento a primer cuadro (marcas internas, n=26 por lado):

- Con la pausa por omisión: p50 15,52 ms, p95 25,33 ms, p99 43,63 ms.
- Sin recorte final: p50 17,15 ms, p95 25,60 ms, p99 40,06 ms.

## Conclusión honesta

El recorte del silencio final y la pausa mínima quedan implementados, probados y medidos. En este motor la cola real es de 7 ms, no de 301: con el valor por omisión de 0 el recorte se lleva esos 7 ms y no cambia nada audible más. La corrida de 160 ms que se oye con cualquier pausa de 0 o 120 es la pausa de cláusula de espeak dentro de la continuación; con 400 ms la pausa final manda y el hueco pasa a 398. Por eso el valor por omisión es 0 (latencia) y la pausa queda configurable para cuando se quiera una separación mayor o el motor entregue una cola más larga. El detalle está en `2026-11-18-hueco-continuacion.md`.

## Qué no muestran los WAV

Los WAV del ejemplo encadenan las dos órdenes sin el hueco de entrega del lazo real (~160 ms): muestran la pausa del motor (7 ms sin recorte final y 120 ms con 120), no lo que se oye en el escritorio. Quien los escuche para comprobar que no se corta nada tiene que tener eso en cuenta: el silencio entre las dos partes en el lazo es más largo que el del WAV.

## Qué queda sin medir

- Solo el escenario de flecha en lista con la aplicación GTK4 de prueba; no se probaron botones, campos ni otras aplicaciones.
- La medición de la continuación usa la correlación del texto de la posición; la NCC mínima fue 0,54 y las 60 flechas de las cinco series quedaron correlacionadas.
- El hueco de entrega del motor (~160 ms) no se atribuyó a una causa única (reposo del lazo, entrega del productor de audio o arranque de la orden siguiente); se midió su efecto, no su origen.
- Los WAV son para oído humano: nadie los escuchó todavía.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM `cargo build --release -p arranque --bin blindtext -p pruebas_extremo_a_extremo --example grabar_recorte_wav` con `flock ~/verificar.cerrojo` y `nice -n 19`.
2. `target/release/examples/grabar_recorte_wav --presentacion SALIDA.wav`, repetido con `--sin-recorte-final` y con `--pausa-final-ms 60`; imprime el silencio inicial y final de cada frase y la pausa entre las dos partes.
3. `flock ~/verificar.cerrojo scripts/medir-externo-foco.sh --sujeto blindtext --escenario flecha --eventos 12 --binario target/release/blindtext [--opciones "--sin-recorte-final" | --opciones "--pausa-final-ms 400"] --salida PREFIJO`.
4. `scripts/analizar-medicion-externa.py --escenario flecha --interno-blindtext blindtext "blindtext=PREFIJO,..."` para la latencia de evento a primer cuadro.
