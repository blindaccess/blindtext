# Costo de una marca de latencia por el puerto `RegistroLatencia` (f01.026)

Fecha: 2026-11-20 (medido en la VM el 2026-11-18). Rama `worktree-agent-a96446a1089823460`, sobre main 1.02.20.

## Qué se mide

El costo de escribir una marca (etapa, causa y hora) a través del puerto `RegistroLatencia`, tal como la escribe el lector: `RegistroEnAnillo` (el adaptador de `crates/arranque/src/lector/registro.rs`) sobre el anillo preasignado de `concurrencia`. Dos series:

- Puerto: `RegistroLatencia::marcar(etapa, causa, nanos)` con la hora ya dada. Es lo que cuesta la escritura en el anillo.
- Marcador con reloj: `Marcador::marcar(etapa, causa)`, que además lee `CLOCK_MONOTONIC` (por `Instant::elapsed`) y llama al puerto. Es lo que paga el camino rápido en cada etapa.

El objetivo de f01.026 es menos de 50 ns por marca. La marca cruda de `concurrencia/src/marcas.rs` ya había dado 2,0 a 2,6 ns; esta medición pasa por el puerto y por el marcador.

## Método

- Prueba `costo_de_una_marca_por_el_puerto` de `registro.rs`, en depuración solo comprueba que corre (20 tandas, sin números que valgan): `cargo test --release -p arranque costo_de_una_marca -- --nocapture`. La serie de abajo se midió con la prueba marcada como ignorada y la orden con `--ignored`; el código de la serie es el mismo.
- VM de pruebas (Debian 13, kernel 7.2.12, 4 vCPU, Intel i5-1240P emulada, reloj `kvm-clock`), release, dentro de `flock` y `nice -n 19`, con otras cargas de la VM en reposo (carga 0,2).
- Cada muestra es una tanda de 2048 marcas cronometradas con un solo par de lecturas del reloj; el resultado es el costo medio por marca de esa tanda, en centésimas de nanosegundo. Así el costo de leer el reloj para medir (unos 25 ns) se reparte entre las 2048 marcas y no ensucia el número.
- Entre tanda y tanda, fuera del cronómetro, se vacía el anillo (4096 ranuras), como haría el hilo lector; ninguna marca se perdió por anillo lleno.
- n = 20.000 tandas por serie (40,9 millones de marcas por serie). Percentiles por rango más cercano, el cálculo de `concurrencia::latencia::percentiles`.

## Resultado

- Puerto `RegistroLatencia`: p50 1,80 ns, p95 2,15 ns, p99 2,28 ns, máximo 8,65 ns.
- Marcador con lectura del reloj: p50 25,87 ns, p95 30,39 ns, p99 32,75 ns, máximo 177,50 ns.

Los dos quedan por debajo de los 50 ns del objetivo, también en el p99 y en el máximo de una tanda.

## Límites

- Es el costo medio de una tanda de 2048 marcas seguidas con el anillo caliente en la caché. Una marca suelta tras un periodo largo sin marcar (anillo frío) puede costar más; no se midió.
- Los percentiles son de tandas, no de marcas individuales: un pico aislado de una sola marca queda promediado en su tanda. El máximo de tanda (177 ns por marca, o unos 363 µs de tanda) es el peor promedio visto, no el peor caso de una marca.
- La VM no es hardware físico (riesgo r08): el reloj es `kvm-clock` y la lectura del reloj cuesta más que con `tsc` directo. Falta repetir en hardware real (f01.033).
- No incluye el costo de la causa: elegirla (generador atómico, `fetch_add`) y buscar su tecla (arreglo de ocho) ocurre una vez por evento, no por marca, y no se midió por separado.
- Un solo productor por anillo: el hilo del lazo, el hilo de entrada y el callback de audio tienen su anillo cada uno. No se midió con dos hilos escribiendo en anillos distintos a la vez.

## Costo de la causa en el recorrido del foco (A/B, revisión de Claude)

La línea base del banco sintético se regeneró con este cambio y el tramo de evento a foco resuelto pasó de 63 a unos 100 µs de mediana. Para separar el cambio del estado de la VM, Claude corrió el banco sintético alternando las dos versiones el mismo día: 1.02.20 y esta rama, en dos rondas de cinco corridas cada una (semillas 1 a 10, perfil dev, 60 focos por corrida, 600 causas por versión). Las cifras se calcularon desde las marcas crudas de cada causa, porque las dos versiones parten el tramo distinto.

- Evento recibido a foco resuelto: 1.02.20 p50 109,8 µs, p95 155,0 µs, p99 171,8 µs; esta rama p50 118,9 µs, p95 160,8 µs, p99 177,3 µs.
- Evento recibido a orden a voz: 1.02.20 p50 121,5 µs, p95 166,4 µs, p99 182,4 µs; esta rama p50 129,9 µs, p95 172,6 µs, p99 196,4 µs.

La diferencia es de unos 9 µs de mediana y 6 µs de p95 en perfil de depuración, alrededor del 0,1 % de los 11 ms de evento a primer cuadro audible. Los 63 µs de la línea base anterior eran del estado de la VM del 2026-11-16: hoy 1.02.20 solo ya da 110 µs. En release la diferencia debería ser menor; no se midió.

