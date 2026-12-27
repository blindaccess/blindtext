# Recorte del silencio inicial de la voz (f01.027, f10.019)

Fecha: 2026-11-16. Estado: medido en la VM con el sumidero nulo; **pendiente de oído** (nadie ha escuchado todavía si el recorte se come consonantes). Datos crudos en `docs/mediciones/2026-11-16-recorte-silencio/series/` y WAV para escuchar en `docs/mediciones/2026-11-16-recorte-silencio/`.

## Qué se midió y por qué

La medición de Codex (rama `codex`, `docs/mediciones/2026-11-16-componentes-primer-pcm/`) encontró que espeak entrega unas 859 muestras de ceros (unos 39 ms a 22.050 Hz) antes de la primera muestra con señal en la frase de prueba. Las marcas de `hablar-foco` medían el primer PCM escrito y el primer cuadro entregado, que son la primera muestra copiada, sea o no silencio: esos 39 ms estaban escondidos en la latencia que oye el usuario.

- f01.027: nueva etapa `primer_cuadro_audible` (número 6). El callback de audio la escribe una vez por frase, con la hora del callback más el lugar de la primera muestra distinta de cero dentro de la salida, pasado a tiempo a la frecuencia de la voz (22.050 Hz). La hora se toma después de procesar, así que la marca se pasa de la real en lo que tarda el procesador (microsegundos). El procesador de audio informa ese lugar en `ResumenAudio::primera_no_nula`, ya con el fundido de entrada aplicado. Sin reservas, cerrojos ni registros en el callback.
- f10.019: `RecorteSilencioInicial` en el hilo de voz. Por orden, omite solo las muestras `i16` exactamente cero hasta la primera distinta de cero y conserva todo el sufijo (ceros interiores y finales, y las muestras de ±1). Atraviesa trozos enteros de silencio, que no llegan a publicarse. Cada orden empieza con un estado nuevo. Activado por omisión (`ConfiguracionEspeak::recortar_silencio_inicial`); `hablar-foco --sin-recorte` lo desactiva. El diseño sigue el parche experimental de Codex, sin aplicarlo a ciegas.

## Cómo se midió

- VM 201 (Debian, 4 vCPU compartidas), `release` con LTO completo, GNOME 48.7 headless, PipeWire 1.6.11 privado con sumidero nulo, eSpeak NG. Una compilación a la vez, bajo `flock` y `nice -n 19`.
- **Mismo binario** para los dos lados: `blindtext` compilado una vez; «sin» es `--sin-recorte` y «con» es el valor por omisión. Ciclo del grafo de 1024 cuadros a 48 kHz (470 muestras a 22.050 Hz, 21,3 ms), adelanto de dos ciclos, `node.latency` 128/22050: la configuración de la medición `2026-11-16-corte-mismo-ciclo`.
- `scripts/medir-series-hablar-foco.sh --eventos 60`, orden ABBA: sin, con, con, sin, sin, con. Tres series por lado, 60 cambios de foco cada una. En dos series «sin» el teclado virtual de mutter no abrió y el guion las repitió (comportamiento ya conocido); las series que cuentan son las completas.
- Percentiles por rango más cercano, `scripts/analizar-series-hablar-foco.py` (ahora también imprime el tramo a primer cuadro audible por frase), en microsegundos, agregado de las tres series de cada lado. «Orden» es la etapa `orden_a_voz`.
- Las tres frases de prueba que mueve la aplicación gtk son «Aceptar, botón», «Cancelar, botón» y «texto»; el foco inicial de GNOME agrega unas pocas veces «Main stage, ventana» (tres por lado), que se dejan en el agregado como en las mediciones anteriores.

## Silencio inicial por frase (ejemplo `grabar_recorte_wav`, sin recorte)

- «Aceptar, botón»: 0 muestras de silencio inicial (empieza con vocal).
- «Cancelar, botón»: 859 muestras, 38,96 ms.
- «texto»: 1.080 muestras, 48,98 ms.

El recorte omite exactamente esas muestras (27.151, 25.843 y 9.575 muestras con recorte; 27.151, 26.702 y 10.655 sin él). Dato nuevo respecto de la medición de Codex: el silencio inicial depende de la primera consonante de la frase. Una frase que empieza con vocal no tiene prefijo que recortar, así que el recorte no mejora esa frase.

## Resultados (VM, sumidero nulo)

Sin recorte (n=176 con primer cuadro audible, 181 con primer PCM):

- Orden a primer PCM escrito: p50 135, p95 317, p99 580 us.
- Orden a primer cuadro entregado: p50 11.033, p95 21.033, p99 21.436 us.
- Orden a primer cuadro audible: p50 53.764, p95 73.637, p99 74.838 us.
- Punta a punta (evento a primer cuadro audible): p50 53.780, p95 73.679, p99 74.865 us.
- Primer cuadro entregado a primer cuadro audible: p50 43.349, p95 53.533, p99 53.695 us.

Con recorte (n=179 con primer cuadro audible, 184 con primer PCM):

- Orden a primer PCM escrito: p50 139, p95 324, p99 653 us.
- Orden a primer cuadro entregado: p50 11.349, p95 21.043, p99 21.503 us.
- Orden a primer cuadro audible: p50 14.626, p95 25.289, p99 25.903 us.
- Punta a punta (evento a primer cuadro audible): p50 14.641, p95 25.301, p99 25.930 us.
- Primer cuadro entregado a primer cuadro audible: p50, p95 y p99 de 4.399 us (todas las frases, 97 muestras).

Lectura:

- El recorte baja la latencia audible de punta a punta en unos 39,1 ms en la mediana (53,8 a 14,6 ms), 48,4 ms en p95 y 48,9 ms en p99. Las medianas por serie no se solapan: sin 53,8, 53,2 y 54,3 ms; con 14,6, 13,4 y 15,1 ms (orden a primer cuadro audible).
- Por frase, orden a primer cuadro audible, p50 sin y con: «Cancelar, botón» 53,8 y 15,1 ms (diferencia 38,6 ms, lo esperado de 859 muestras); «texto» 66,3 y 16,3 ms (50,0 ms, lo esperado de 1.080 muestras); «Aceptar, botón» 11,2 y 11,2 ms (sin cambio, no tiene prefijo).
- Primer PCM escrito y primer cuadro entregado no cambian, como se esperaba: miden la primera muestra copiada, y los ceros se copian igual. Antes del recorte esas dos cifras subestimaban lo que oye el usuario en hasta 49 ms para «texto».
- Con recorte siguen quedando 4,4 ms entre entregado y audible, siempre los mismos: la cola de fundido de la voz cortada ocupa las 96 primeras muestras del ciclo (`MUESTRAS_FUNDIDO`) y la muestra 97 sería la primera de la voz nueva con el fundido de entrada en cero (esa última parte es una lectura de los números, no se comprobó en el código del fundido). No es silencio de espeak: es el diseño del corte (f09.039) y la mayor parte del piso de 14,6 ms (11,3 ms hasta entregar más esos 4,4 ms). No se tocó.
- Contadores del callback por serie: marcas perdidas, cero en las seis; frases cuyo primer PCM esperó lugar, cero en las seis. Vacíos tras datos: 8, 7 y 9 sin recorte; 19, 19 y 19 con recorte. Interpretación sin comprobar: con el recorte «texto» (0,43 s) termina por sí mismo antes del siguiente cambio de foco más veces que sin él (0,48 s), y ese final natural cuenta como vacío tras datos; no se distinguió de una subcorrida y sin oído no se puede descartar. Escrituras bloqueadas: 3.875 a 3.962 con recorte y 3.947 a 4.064 sin él, sin diferencia relevante.

## WAV para escuchar (pendiente de oído)

- `docs/mediciones/2026-11-16-recorte-silencio/sin-recorte.wav` y `con-recorte.wav`: mono de 16 bits a 22.050 Hz, las tres frases en orden («Aceptar, botón», «Cancelar, botón», «texto»), cada una precedida de 300 ms de silencio digital y la última seguida de otros 300 ms. Generados con el ejemplo `grabar_recorte_wav` (`cargo run --release -p pruebas_extremo_a_extremo --example grabar_recorte_wav [--sin-recorte] ARCHIVO.wav`), por el mismo camino del producto (`Espeak::sintetizar`).
- Comprobado por programa: al quitar de los dos archivos las corridas de ceros de 6.000 o más muestras (los silencios de relleno más el prefijo), lo que queda es idéntico muestra a muestra (62.107 muestras). Es decir, el audio con recorte es el audio sin recorte sin sus ceros iniciales, nada más.
- **Pendiente de oído:** que el usuario confirme si «Cancelar» y «texto» conservan intactos sus ataques (la «k» y la «t» iniciales) en `con-recorte.wav` frente a `sin-recorte.wav`. La igualdad de muestras no prueba percepción. Mientras no lo confirme, el recorte queda activado por omisión en el código pero no debe darse por aceptado como mejora del producto.

## Lo que no se midió

- Sonido real: el sumidero es nulo. La hora audible es una marca de software (callback más desplazamiento), sin la latencia posterior del grafo, del conversor ni del hardware.
- Hardware real y otras voces. Con una voz neuronal el prefijo será otro.
- Subcorridas audibles: los contadores de la tabla anterior no las distinguen de finales naturales.
- Otras frases: solo las tres de la prueba (una de ellas sin prefijo).
- Consonantes oclusivas al principio con un umbral distinto de cero: el recorte es exacto (solo ceros), no hay umbral.

## Verificación

- Mac: `cargo fmt`, `clippy --workspace --all-targets --all-features -D warnings` nativo y `x86_64-unknown-linux-gnu`, `cargo test -p pruebas_arquitectura` (143, 6 y 12 pruebas), detector del estándar en modo `topes` y `duplicacion` (aprobada; la lista congelada se achica en tres entradas).
- VM: `clippy` del workspace, pruebas de `infraestructura_voz` (77), `infraestructura_audio` (92), `arranque` (32), `banco_latencia`, `mensajes`, y las pruebas de reservas (`reservas_voz`, `reservas_audio`, `reservas_deletreo`), todas en verde.
- Sin correr: `scripts/verificar.sh` completo (audit, deny, la serie de emojis y el resto de la compuerta).

## Reproducción

1. Compilar en la VM `cargo build --release -p arranque` y `cargo build --release -p pruebas_extremo_a_extremo --example grabar_recorte_wav`.
2. `scripts/medir-series-hablar-foco.sh --eventos 60 DIRECTORIO "sin@RUTA@--sin-recorte" "con@RUTA@" "con@RUTA@" "sin@RUTA@--sin-recorte" "sin@RUTA@--sin-recorte" "con@RUTA@"`.
3. `scripts/analizar-series-hablar-foco.py DIRECTORIO/sin-*.txt` y lo mismo con `con-*.txt`.
