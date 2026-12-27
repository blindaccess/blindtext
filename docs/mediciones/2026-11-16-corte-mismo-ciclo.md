# Corte y frase nueva en el mismo ciclo de audio (f01.027, f09.039, f09.037)

Fecha: 2026-11-16. Estado: series principales, de control y con mínimo de PipeWire bajo hechas y analizadas. Falta la prueba larga bajo carga y la decisión sobre el valor por omisión de `node.latency` (no se cambió). Diseño en `docs/decisiones/0051-corte-en-el-mismo-ciclo.md`. Datos crudos en `docs/mediciones/2026-11-16-corte-mismo-ciclo/` (y `quantum-32/`).

## Cómo se midió

- VM 201 (Debian, 4 vCPU compartidas), `release` con LTO completo, GNOME 48.7 headless, PipeWire 1.6.11 privado con sumidero nulo, eSpeak NG. Una compilación a la vez, sin otra carga.
- Antes (A): commit `e173348` (f01.027), que solo agrega la marca de primer cuadro entregado y no cambia el comportamiento de HEAD anterior. Se usó en vez de HEAD (`76178b2`) porque ese binario no tiene la marca nueva y no podría decir el primer cuadro entregado. Después (B): commit `9cf3a33` (f09.039 y f09.037 con la latencia por omisión de siempre, 128/22050 y adelanto de dos ciclos).
- `scripts/medir-series-hablar-foco.sh`, 60 eventos por serie, orden ABBA: A B B A A B (tres series por lado). Después, con B, `--latencia 256 --latencia-base 48000` (L256) y `--latencia 128 --latencia-base 48000` (L128) en orden L256 L128 L128 L256 L256 L128. Una serie de B falló al abrir el teclado virtual y se repitió (guion).
- Percentiles por rango más cercano, `scripts/analizar-series-hablar-foco.py`, todo en microsegundos, agregado de tres series. «Cuadro entregado» es el primer callback que copia muestras de la frase nueva al búfer del grafo; es una marca de software, no sonido.

## Resultado principal: ciclo del grafo de 1024 cuadros a 48 kHz (470 muestras a 22,05 kHz, 21,3 ms)

- Orden a primer PCM escrito. A: n=184, p50 4.583, p95 20.359, p99 21.125, máximo 21.237. B: n=183, p50 140, p95 337, p99 521, máximo 771. La bimodalidad desapareció.
- Orden a primer cuadro entregado. A: n=180, p50 26.685, p95 41.664, p99 42.323, máximo 42.389. B: n=179, p50 11.058, p95 20.509, p99 21.607, máximo 21.720. En A son dos ciclos del grafo tras un corte; en B uno como máximo, repartido entre 0 y 21 ms según en qué momento del ciclo cae la orden (por eso la mediana es de unos 11 ms).
- Evento a primer PCM escrito. A: p50 4.612, p95 20.374, p99 21.140. B: p50 157, p95 359, p99 545.
- Evento a primer cuadro entregado (punta a punta). A: p50 26.710, p95 41.699, p99 42.404. B: p50 11.074, p95 20.523, p99 21.625.
- Series por separado (orden a primer cuadro, p50): A 25.224, 25.810, 29.470; B 11.328, 10.923, 10.707. Sin deriva visible entre series.
- Contadores. Vueltas con el anillo sin lugar (`escrituras_bloqueadas`): A 3.276, 3.170, 3.366; B 3.896, 4.080, 3.980 (ahora incluyen esperar al adelanto, que es lo previsto). Frases cuyo primer PCM esperó lugar: A 41, 39, 40; B 0, 0, 0. Marcas perdidas: cero en las seis series.
- Callback en B (por serie): 1.482 callbacks, 58 o 59 parciales, 8 o 9 vacíos tras datos, de 39.842 a 40.730 muestras obsoletas descartadas (unos 620 a 636 bloques de 64), ciclos de 470 a 498 cuadros. A no tiene estos contadores (su binario es anterior).

## Serie de control: el mismo binario sin adelanto

`--adelanto 0` (B0) y B, ABBA: B0 B B B0 B0 B (`control-adelanto-0/`), ciclo de 470, tres series por lado. Aísla el efecto del adelanto del resto de los cambios de f09.039.

- B0, orden a primer PCM escrito: n=183, p50 3.377, p95 18.824, p99 21.439. Orden a primer cuadro entregado: n=177, p50 25.658, p95 40.994, p99 42.777. Es lo mismo que A: la mejora sale del adelanto, no del resto del código.
- B (misma tanda), orden a primer PCM escrito: n=183, p50 143, p95 335, p99 570. Orden a primer cuadro entregado: n=180, p50 11.075, p95 21.026, p99 21.464.
- Frases cuyo primer PCM esperó lugar: B0 38, 41, 39; B 0, 0, 0.
- Callback por serie. B0: 1.468 callbacks, 19 a 21 parciales, 37 a 39 vacíos tras datos, de 339.928 a 340.796 muestras obsoletas descartadas. B: 1.482 a 1.552 callbacks, 57 a 60 parciales, 10 vacíos tras datos, de 39.719 a 40.786 muestras descartadas.
- Lectura: sin adelanto el anillo de 8.192 muestras se llena de voz que se descarta (unas 340.000 muestras, 15 s de audio, descartadas por serie, contra 40.000). Con adelanto no hay más vacíos tras datos que sin él (10 contra 38 por serie), así que a ciclo de 470 los contadores no muestran subcorridas nuevas. Los parciales suben a uno por frase (57 a 60 de 62 focos) porque el primer callback tras un corte lleva la cola del fundido y las muestras que ya entraron; no se interpretó como falla. Que no haya hueco audible no se comprobó.

## Cuanto efectivo y node.latency

- `pw_stream_get_time` en la VM: `size` 470, tasa 1/48000, `delay` 0, `buffered` 28. Es lo mismo con 128/22050, 256/48000 y 128/48000: el ciclo no cambió (470 a 498 cuadros en el callback).
- Causa: el `pipewire.conf` de PipeWire fija `default.clock.min-quantum = 1024` cuando corre en una máquina virtual (regla `cpu.vm.name`). En esta VM `node.latency` no puede bajar el ciclo.
- Para ver qué haría con un mínimo bajo se repitió con una copia del prefijo de PipeWire con `min-quantum = 32` (dos series por condición, `quantum-32/`). Cuanto efectivo: 128/22050 da `size` 118 (ciclos de 117 a 145); 256/48000 da 118; 128/48000 da 59 (ciclos de 58 a 86). El pedido en base 22.050 se redondea a un ciclo de 256 cuadros a 48 kHz.
- Con ese mínimo, orden a primer PCM escrito y orden a primer cuadro entregado. A (128/22050, sin adelanto): primer PCM p50 1.390, p95 5.050, p99 5.515; primer cuadro p50 6.827, p95 10.393, p99 10.663 (n=120). B (128/22050): primer PCM p50 134, p95 282, p99 391; primer cuadro p50 2.825, p95 5.071, p99 5.366 (n=116). L256: primer cuadro p50 2.739, p95 5.290, p99 5.449. L128: primer cuadro p50 3.512, p95 5.174, p99 5.359. Con ciclos de 118 cuadros, B es de 2,4 a 2,5 veces mejor que A en la mediana.
- Vacíos tras datos por serie en B: 8 o 9 con ciclo de 470; 18 a 20 con 118; 59 o 60 con 59. Con menos de 62 frases por serie, esto sube con la frecuencia de callbacks y no se sabe si son subcorridas o el fin de cada frase; con ciclos chicos no hay serie de control y queda sin interpretar.
- El valor por omisión de `node.latency` no se cambió (sigue 128/22050): en la VM no tiene efecto medible con el mínimo de fábrica, y el efecto con el mínimo bajo (menos de 6 ms de primer cuadro) no se probó contra subcorridas audibles ni en hardware real.

## Lo que no se midió

- Sonido: el sumidero es nulo, nadie oyó nada. Un hueco por subcorrida no se detecta con estos contadores.
- Una serie de control `--adelanto 0` con ciclos chicos (mínimo de PipeWire en 32): solo se hizo a ciclo de 470.
- La prueba de diez minutos bajo carga con adelanto de dos ciclos y ciclos chicos: pendiente (f09.037).
- Hardware real: el despertar de CPU, el mínimo de PipeWire y el efecto real de `node.latency` siguen sin medirse.
- Un corte con el lazo ocupado en una consulta lenta al bus, o varios cortes seguidos que llenen el anillo de bloques obsoletos.

## Reproducción

1. Compilar en la VM los dos binarios con `cargo build --release -p arranque` (A en un árbol del commit `e173348`, B en el actual).
2. `scripts/medir-series-hablar-foco.sh --eventos 60 DIRECTORIO "A@RUTA_A@" "B@RUTA_B@" "B@RUTA_B@" "A@RUTA_A@" "A@RUTA_A@" "B@RUTA_B@"`; para otras latencias, `"L128@RUTA_B@--latencia 128 --latencia-base 48000"`.
3. `scripts/analizar-series-hablar-foco.py DIRECTORIO/B-*.txt` (agrega las líneas `audio_callback` y `cuanto_efectivo` de cada serie).
4. Para el mínimo bajo: copiar el prefijo de PipeWire (enlaces a `lib` y `bin`, copia de `share/pipewire`), cambiar `default.clock.min-quantum = 1024` por 32 en la regla de la VM y pasar `BLINDTEXT_PIPEWIRE_PREFIX` al guion.
