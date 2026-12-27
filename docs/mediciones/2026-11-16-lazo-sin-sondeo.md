# Lazo del núcleo sin sondeo (f11.029)

Fecha: 2026-11-16. Rama de trabajo del agente de Claude, base main 1.01.98. Datos crudos en `docs/mediciones/2026-11-16-lazo-sin-sondeo/`. Diseño y límites en `docs/decisiones/0050-lazo-sin-sondeo.md`.

## Qué cambió

Antes, mientras había voz en curso, el lazo de `hablar-foco` dormía 250 µs entre trozos (`ESPERA_VOZ`): sondeaba. Ahora tiene un solo punto de espera, `thread::park_timeout` dentro de `Vivo::esperar`, y lo despiertan:

- El bus de accesibilidad: el emisor de eventos hace `unpark` del consumidor (ya era así).
- La voz: el trabajador de espeak hace `unpark` del hilo registrado con `Espeak::registrar_consumidor` cada vez que publica un bloque de PCM o un fin, cuando termina de procesar una orden y cuando falla la síntesis. No cambió la contrapresión, ni los plazos, ni los cortes, ni la espera de 5 ms.
- El audio: si `ProductorAudio::escribir` no logra meter un bloque, levanta la bandera «esperando espacio» y reintenta una vez. El callback de PipeWire, tras consumir, baja la bandera con un `swap` y hace `unpark` del hilo registrado con `ProcesadorAudio::con_despertar`, una sola vez. Sin bandera no hay `unpark`.

La espera dura hasta el próximo plazo real: el intento de reconexión del bus, el cierre y, como tope, 100 ms (solo para atender las señales de terminación).

## Cómo se midió

- VM 201 (Debian, kernel 7.2.12 cloud, 4 vCPU compartidas, CPU del anfitrión i5-1240P), perfil `release` (lto fat), GNOME 48.7 headless, PipeWire 1.6.11 privado con sumidero nulo, eSpeak NG 1.52. Las compilaciones y las corridas fueron secuenciales y sin otra carga.
- Antes: commit `ab46c06` (main 1.01.98, el esqueleto andante) compilado en `~/blindtext-base`. Después: esta rama. Mismo guion, mismo día, mismo orden de corridas: tres series del antes y luego tres del después, `scripts/pruebas-hablar-foco.sh --eventos 60 --cpu-ocioso 10`. Una serie del después falló dos veces al abrir el teclado virtual de mutter (falla conocida) y se repitió; el guion reintenta hasta tres veces.
- Percentiles por rango más cercano, igual que `banco_latencia`, con `scripts/analizar-series-hablar-foco.py` (contrastado con `resumir_marcas` en una serie: mismas cifras). Todo en microsegundos.

## Despertar de `park_timeout` (objetivo: 100 µs en p99)

`cargo run --release -p banco_latencia --example despertar_park`: un hilo toma la hora monotónica y hace `unpark`; el otro, dormido en `park_timeout`, toma la hora al volver. 10.000 repeticiones por corrida, pausas aleatorias de 200 a 2000 µs. Tres corridas en la VM:

- p50 111,0 / 110,8 / 80,3.
- p95 136,1 / 135,0 / 129,4.
- p99 155,6 / 157,6 / 152,2.
- máximo 245,6 / 307,9 / 295,7.

**El objetivo de 100 µs en p99 no se cumple en la VM: p99 de 152 a 158 µs.** Lo que hay medido sobre la causa:

- Con los dos hilos fijados a la misma CPU (`taskset -c 2`) el despertar baja a p50 4,4, p95 14,9, p99 20,6 y máximo 57,0. Con dos CPUs (`taskset -c 1,2`) vuelve a p50 112,9 y p99 156,9. El costo está en despertar una CPU ociosa, no en el código del despertar.
- La VM no tiene `cpuidle` (driver `none`): una vCPU ociosa ejecuta `HLT`, que sale al anfitrión, y despertarla cuesta un IPI y una entrada a la VM. En hardware real el costo depende del estado de reposo de la CPU y no se midió.
- Con la prueba tal cual (CPUs libres, hilos que el planificador reparte) lo que se puede afirmar es el número de arriba. Que en una máquina real baje de 100 µs es una expectativa, no un resultado.

## Series de punta a punta (evento recibido a primer PCM escrito)

Antes (tres series, 181 causas completas, 3 incompletas): p50 5.048; p95 19.471; p99 20.771; máximo 21.346. Después (tres series, 183 causas completas, 3 incompletas): p50 5.070; p95 19.994; p99 20.992; máximo 21.005. Referencia del esqueleto andante de la medición anterior: p50 4.996; p95 20.089.

**No hay mejora ni empeoramiento en el agregado: la latencia de punta a punta sigue dominada por otra cosa** (ver abajo). Por serie, p50 de punta a punta: antes 4.972 / 5.040 / 5.608, después 4.994 / 5.177 / 4.645; p95 antes 19.587 / 18.815 / 19.471, después 19.797 / 20.141 / 19.816.

Por frase (agregado de las tres series, punta a punta):

- «Aceptar, botón» (sigue a una frase corta): antes n=59, mediana 343, p95 611, máximo 8.705; después n=57, mediana 166, p95 282, máximo 309. Aquí sí se nota el fin del sondeo de 250 µs: la mediana baja 177 µs y el máximo deja de tener la cola de 8,7 ms.
- «Cancelar, botón»: antes mediana 10.755, p95 19.940; después 10.819 y 20.373.
- «texto»: antes mediana 9.859, p95 19.135; después 10.524 y 20.360.

Por tramo (agregado, después): evento recibido a foco resuelto p50 15,9, p95 34,0, p99 95,2; foco resuelto a orden a voz p50 1,7, p95 8,6, p99 11,9. Son iguales a los de antes dentro del ruido.

## Por qué la latencia es bimodal (hallazgo, con evidencia)

El esqueleto andante atribuyó los 9 a 21 ms a una hipótesis sobre el trabajador de espeak. **Los datos dicen que no es espeak ni su espera de 5 ms.**

- El primer PCM de espeak solo, sin PipeWire (`cargo run --release -p pruebas_extremo_a_extremo --example corte_primer_pcm`, que corta y manda la frase nueva como el lazo y retira PCM como él): con pausas fijas de 500 ms, mediana de 138 a 191 µs y máximo de 225 µs (60 frases). Con pausas aleatorias de 0 a 1200 ms (300 frases): medianas de 137 a 188 µs y máximo de 329 µs. Con el consumo simulado detenido para que el trabajador espere lugar en su anillo durante unos 350 ms (300 frases, `anillo=0`), 86 cortes cayeron en esa espera y su primer PCM tardó 142 µs de media y 211 µs como máximo (antes del cambio) y 142 µs y 309 µs (después). Es decir: cortar al trabajador mientras espera lugar no agrega milisegundos. La espera de 5 ms de `ESPERA` es un tope de tiempo: el consumidor ya hace `unpark` del trabajador al retirar cada mensaje, y el corte y la orden nueva también lo despiertan.
- Lo que sí pasa: las frases largas llenan el anillo de audio (8192 muestras, unos 0,37 s a 22 kHz). Tras un corte, esos bloques quedan en el anillo marcados como obsoletos y solo los retira el callback de PipeWire en su próximo ciclo. Hasta entonces `ProductorAudio::escribir` no acepta nada, y el primer PCM de la frase nueva espera ese ciclo. El máximo observado, de 20,7 a 21,3 ms, coincide con una cuántica de 1024 muestras a 48 kHz (21,3 ms), la usual de PipeWire. No se verificó la cuántica de esta instancia, así que la coincidencia es un indicio y no una prueba.
- La cuenta que lo comprueba (nuevos contadores de `hablar-foco`): en las tres series del después, `primer_pcm_tras_espera_de_lugar` fue 41, 41 y 40 de unos 61 focos, y las causas con más de 1 ms de punta a punta fueron 39, 39 y 38. Las frases que siguen a una frase larga («Cancelar» y «texto») son las que esperan lugar; la que sigue a una corta («Aceptar») no. `escrituras_bloqueadas` fue de 3.233, 3.135 y 3.208 vueltas (las vueltas en las que el lazo encontró el anillo sin lugar).
- Qué arregla de verdad: que el anillo de audio no esté lleno cuando llega el corte, o que el corte no deje al productor sin lugar. Por ejemplo, limitar cuánto audio de la generación vigente se escribe por delante del callback (unos pocos cientos de muestras en vez de 8192) y contar para ese límite solo lo vigente. No se hizo: es un cambio de contrato de `ProductorAudio` y de cuánto audio hay en vuelo, y no es parte de f11.029 ni de la espera de espeak. Queda como punto nuevo propuesto.

## CPU del proceso

`/proc/PID/stat` (utime más stime, 100 ticks por segundo), tres series por lado.

- Mientras la aplicación mueve el foco (alrededor de 30 s con voz casi continua): antes 136, 146 y 139 ticks (de 1,36 a 1,46 s de CPU, 4,6 % de una CPU); después 17, 16 y 17 ticks (0,17 s, 0,5 %). Es la baja esperada al quitar el despertar cada 250 µs.
- Proceso ocioso, 10 s sin cambios de foco: antes 1, 2 y 2 ticks; después 1, 1 y 1. Casi igual: ocioso ya dormía 100 ms.

## Lo que no se midió

- El despertar en hardware real (estados de reposo de la CPU, sin virtualización): solo la VM de 4 vCPU compartidas, con el despertar de una vCPU ociosa por `HLT`.
- La latencia hasta la salida audible (E6 y E7): la marca sigue siendo la escritura en el anillo de audio. Nadie escuchó nada; el sumidero es nulo.
- El despertar real de PipeWire hacia el lazo no tiene medición propia: los contadores prueban que el lazo esperó lugar y que luego escribió, no cuánto tardó cada `unpark` del callback. La prueba de unidad comprueba la bandera, el `swap` y el `unpark` único, no la planificación del callback de PipeWire.
- Un corte con el lazo ocupado en una consulta lenta al bus (`lote_foco`), otros toolkits y frases largas.
- Orden de las corridas: antes y después fueron en bloques (tres y tres), no alternadas. La VM no mostró deriva visible, pero no se comprobó.
- La espera de 5 ms `ESPERA` y el troceado de espeak no se tocaron.

## Reproducción

1. `scripts/vm.sh sincronizar` y, en la VM, `cargo build --release -p arranque -p banco_latencia --example despertar_park` y `-p pruebas_extremo_a_extremo --example corte_primer_pcm`.
2. `scripts/pruebas-hablar-foco.sh --eventos 60 --cpu-ocioso 10 --binario target/release/blindtext --salida SALIDA.txt --prefijo-atspi ~/.local/opt/blindtext`; `SALIDA.txt.notas` trae `cpu_ocioso:` y `cpu_serie:`.
3. `scripts/analizar-series-hablar-foco.py SALIDA.txt ...` o `cargo run -p banco_latencia --example resumir_marcas < SALIDA.txt`.
4. `target/release/examples/despertar_park` y `corte_primer_pcm 300 0 [anillo]` (`anillo` en muestras; `0` deja al trabajador esperando lugar).
