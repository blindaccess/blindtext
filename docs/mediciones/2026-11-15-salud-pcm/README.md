# Costo de la guardia PCM y primer PCM calentado

La primera comparación registra la duración de `PreparacionEspeak::nueva()` en ocho procesos Linux de la misma VM y biblioteca, en orden v1.01.86, candidato, candidato, v1.01.86; luego candidato, v1.01.86, v1.01.86, candidato (ABBA/BAAB). Cada revisión tiene cuatro observaciones independientes, sin combinar procesos:

- v1.01.86: 3 110 675, 3 006 771, 2 960 916 y 2 787 903 ns; rango 2 787 903–3 110 675 ns.
- candidato 44b9474: 2 971 042, 2 918 108, 2 967 847 y 2 873 660 ns; rango 2 873 660–2 971 042 ns.

Son cuatro valores por revisión, una muestra pequeña. No demuestran mejora ni ausencia de costo y no permiten afirmar significación estadística. El host y la caché de páginas no estaban fríos. El JSON conserva procedencia, revisión, orden, fuentes, hashes y carga del host.

La medición de primer PCM es aparte. Cada una de las dos series contiene 25 pedidos, con el centinela de preparación ya completado: uno inicial, cuatro de calentamiento y veinte mediciones. Las duraciones de `PreparacionEspeak::nueva()` fueron 3 857 666 y 4 012 718 ns. El primer pedido de cada serie dio 42 439 878 y 42 300 208 ns. Para los veinte pedidos medidos, p50 fue 42 200 558 y 42 267 552 ns; p95, 42 577 534 y 42 558 231 ns. La duración del constructor se registra en los JSON `preparacion-N.json`, fuera del CSV de anuncio.

El intervalo del anuncio termina al observar el primer PCM finito y no nulo dentro del callback, antes de `queue_buffer`. No es tiempo desde una tecla, consumo o presentación de audio ni sonido físico. La línea de primer PCM posterior a la guardia ya corresponde a un backend calentado; no se trata como cold start ni se equipara con las series históricas previas a la guardia. El centinela `c"a"` produjo 4355 muestras en esta sonda; no se exige que coincida la onda o el conteo de una frase de sondas anteriores.

El controlador `medir_preparacion.py`, la sonda y los JSON/CSV preservan esta corrida. Se omitieron logs y binarios.
