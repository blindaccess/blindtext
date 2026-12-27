# Atribución de los 42 ms de la orden al primer PCM (f10.018)

Fecha: 2026-11-19. Punto f10.018 de `docs/plan/f10-espeak-ng-en-proceso.md`. Este documento no repite mediciones: arma la atribución con las cifras que ya están en `docs/mediciones/`, cita cada fuente y agrega una sola medición nueva, la del remuestreo, que faltaba. Todo en la VM de pruebas (Debian 13, 4 vCPU, GNOME Shell 48.7 headless, PipeWire 1.6.11 privado con sumidero nulo, eSpeak NG 1.52). Es una VM: sirve para comparar y para ver órdenes de magnitud, no es la cifra final de hardware real.

## Qué eran los 42 ms

- La medición `2026-11-13-primer-pcm/` (sonda `primer_pcm`, frase «prueba de voz del lector de pantalla», frecuencia de la voz 22.050 Hz, grafo de PipeWire a 48.000 Hz con ciclo de 1024 cuadros): primera orden 42,045 y 42,504 ms; p50 41,705 y 42,023 ms; p95 42,710 y 42,443 ms; máximo 42,721 y 42,578 ms, en dos procesos de veinte órdenes.
- El inicio es justo antes de `MotorVoz::iniciar`. El fin es la primera muestra `f32` finita y distinta de cero que ve el callback después de `ProcesadorAudio::procesar` y antes de `queue_buffer`. No es el consumo del servidor, ni el sonido físico ni la latencia desde una tecla.
- Lo que importa para atribuirlo: el fin exige una muestra distinta de cero. Si espeak entrega ceros primero, el reloj sigue corriendo sobre silencio.

## Componente 1: el silencio inicial que genera espeak-ng (la mayor parte)

- Es el componente dominante. Con la frase de la sonda, espeak entrega 859 muestras de ceros exactos antes de la primera con señal: 38,96 ms a 22.050 Hz. Fuente: `2026-11-16-recorte-silencio.md` (ejemplo `grabar_recorte_wav`, sin recorte) y la medición de Codex en la rama `codex`, `docs/mediciones/2026-11-16-componentes-primer-pcm/README.md` (prefijo inicial 859 muestras, índice exacto igual en eSpeak y en PipeWire).
- Esos 38,96 ms son cerca del 93 % de los 42 ms. Los 3 ms que quedan son todos los demás componentes juntos (más abajo).
- Depende de la primera consonante de la frase, no de la longitud: «Aceptar, botón» 0 muestras (empieza con vocal), «Cancelar, botón» 859 (38,96 ms) y «texto» 1.080 (48,98 ms). Fuente: `2026-11-16-recorte-silencio.md`.
- Estaba escondido en las marcas de `hablar-foco`: primer PCM escrito y primer cuadro entregado miden la primera muestra copiada, sea o no silencio. Por eso se agregó la etapa `primer_cuadro_audible` (f01.027), que mira la primera muestra distinta de cero. Sin recorte, orden a primer cuadro audible p50 53,8 ms contra 11,0 ms a primer cuadro entregado.
- Lo que se hizo: recorte del silencio inicial en el hilo de voz (f10.019), por omisión. Con recorte, orden a primer cuadro audible p50 14,6 ms, p95 25,3 ms, p99 25,9 ms; por frase, «Cancelar, botón» 53,8 a 15,1 ms (-38,6 ms) y «texto» 66,3 a 16,3 ms (-50,0 ms); «Aceptar, botón» queda en 11,2 ms porque no tiene prefijo. Fuente: `2026-11-16-recorte-silencio.md`. Quedó pendiente de oído: nadie confirmó que el recorte no se come el ataque de la «k» y la «t» (las muestras son idénticas salvo los ceros iniciales, pero eso no prueba percepción).

## Componente 2: el trozo de 60 ms de `espeak_ng_InitializeOutput`

- No agrega espera. El primer bloque de 1.324 muestras se genera en microsegundos; no hay un reloj de 60 ms antes de entregarlo. Fuente: medición de Codex (`componentes-primer-pcm`): primer callback a 21,06 a 21,46 µs con pedidos de 10 y 20 ms y a 21,89 a 22,43 µs con 60 ms (el paquete Debian 1.52.0+dfsg-5 fija el mínimo en 49 ms, no en 60, así que 10 y 20 producen 1.081 muestras).
- En el producto: orden a primer PCM producido p50 0,099 ms con 10 ms, 0,081 con 20, 0,100 con 40 y 0,107 con 60; CPU del hilo de voz 0,37 % contra 0,39 %. El trozo más chico no gana nada y multiplica por seis las llamadas de retorno. Se quedó en 60 ms, configurable (`--trozo-espeak-ms`). Fuente: `2026-11-18-trozo-espeak.md`.
- Atribución: menos de 0,02 ms de los 42. No es la causa.

## Componente 3: arranque de la orden y espera de aceptación en el anillo de audio

- Arranque de la orden en el motor: `iniciar` a primer PCM de espeak tarda 1 ms en el ejemplo `grabar_recorte_wav --presentacion`, también para la orden que sigue a otra, y el trabajador toma una orden 0,0 ms después de terminar la anterior (máximo 0,9 ms) y produce su primer PCM 0,0 a 0,1 ms después de tomarla. Fuente: `2026-11-18-hueco-continuacion.md`.
- Orden a primer PCM escrito en el anillo con la voz ociosa: 0,31 ms de mediana (mínimo 0,28 ms); con el despertar del lazo en 100 µs, 105 a 153 µs. Fuentes: `2026-11-16-esqueleto-andante.md` y `2026-11-17-despertar-100us.md`.
- Espera de aceptación, el componente que sí pesaba: después de cortar una frase larga, el anillo seguía lleno de voz vieja y la frase nueva esperaba lugar hasta el ciclo siguiente. Antes de f09.039: orden a primer PCM escrito p50 4,6 ms, p95 20,4 ms, y 39 a 41 frases por serie de 62 esperaron lugar. Después: p50 0,14 ms, p95 0,34 ms y cero frases esperaron. Fuente: `2026-11-16-corte-mismo-ciclo.md` (series A y B, ABBA, 3 series por lado).
- Atribución a los 42 ms originales: el original no cortaba una frase (pedido sobre voz ociosa), así que le tocan los 0,3 ms de la voz ociosa. Los hasta 20 ms de espera de lugar son del caso de corte, que la sonda original no medía, y ya están resueltos.

## Componente 4: remuestreo de 22.050 a 48.000 Hz

- Hasta hoy nadie lo había aislado: la medición de Codex lo dejó dicho («no se aisló su costo interno») y por eso f10.018 seguía parcial. Esta es la medición nueva.
- Qué hay: el flujo de blindtext es `F32LE` mono a 22.050 Hz y el grafo privado corre a 48.000 Hz. La conversión la hace el nodo `audioconvert` del propio flujo (`resample.quality` 4, `resample.disable` falso), en el bucle de datos de PipeWire, después de nuestro callback. Salida de `pw-dump` con el lector hablando, en `2026-11-19-atribucion-primer-pcm/pwdump.json`.
- Costo de CPU: `pw-profiler` (400 ciclos de 1024 cuadros, unos 8,5 s, voz hablando, sin xruns). Tiempo del nodo del flujo por ciclo, de despertar a terminar: p50 26,7 µs, p95 46,9 µs, p99 61,0 µs, máximo 73,1 µs. Es una cota superior del remuestreo: incluye nuestro callback, la conversión de formato y el remuestreo. Resumen en `2026-11-19-atribucion-primer-pcm/perfil.txt`.
- Latencia propia: el parámetro `Latency` del flujo informa cero (`minNs` 0) y `pw_stream_get_time` informa `delay` 0 y `buffered` 28 cuadros a 48 kHz (0,58 ms), el mismo dato que ya estaba en `2026-11-16-corte-mismo-ciclo.md`. 0,58 ms es el tope de lo que podría retener el conversor; no se midió su retardo de grupo por separado.
- Atribución: el remuestreo cuesta unas decenas de microsegundos de CPU por ciclo y a lo sumo 0,6 ms de retardo. Menos del 1,5 % de los 42 ms. No es la causa y no hay nada que bajar ahí.
- El despertar del nodo después de la señal del grafo (`signal` a `awake`) tiene mediana de 120 µs en esta VM; es parte del ciclo, no del remuestreo.

## Componente 5: ciclo de audio del grafo

- El callback de PipeWire corre una vez por ciclo; el grafo de la VM tiene ciclo de 1024 cuadros a 48 kHz, 21,3 ms (470 muestras a 22.050 Hz). En la VM `node.latency` no lo baja: el `pipewire.conf` fija `default.clock.min-quantum = 1024` cuando corre en una máquina virtual. Fuente: `2026-11-16-corte-mismo-ciclo.md`.
- La orden cae en un punto cualquiera del ciclo, así que entre la orden y el primer callback que lleva la muestra nueva hay entre 0 y un ciclo. Tras un corte, antes de f09.039 eran dos ciclos: orden a primer cuadro entregado p50 26,7 ms, p95 41,7 ms. Con el adelanto de dos ciclos y el corte en el mismo ciclo (f09.039): p50 11,1 ms, p95 20,5 ms, un ciclo como máximo. Fuente: `2026-11-16-corte-mismo-ciclo.md`.
- Con un mínimo de PipeWire de 32 cuadros (copia del prefijo, solo para ver): ciclos de 118 cuadros y orden a primer cuadro entregado p50 2,8 ms, p95 5,1 ms. No se cambió el valor por omisión.
- Con recorte, 4,4 ms más entre primer cuadro entregado y audible: la cola del fundido de la voz cortada ocupa las 96 primeras muestras del ciclo. Es diseño del corte, no silencio de espeak. Fuente: `2026-11-16-recorte-silencio.md`.

## Resumen: de 42 ms a hoy

- 42 ms: la sonda original. De ellos, 39 ms son el silencio inicial de espeak y unos 3 ms todo lo demás.
- Silencio inicial recortado (f10.019): -39 ms en las frases que empiezan con consonante, nada en las que empiezan con vocal.
- Trozo de espeak (f10.020): 0 ms; se queda en 60.
- Espera de aceptación tras un corte (f09.039): de 4,6 ms p50 y 20 ms p95 a 0,14 y 0,34 ms.
- Ciclo de audio: es lo que queda. Hoy el evento de foco a primer cuadro audible tarda p50 11,49 ms, p95 19,60 ms (`2026-11-18-lector-real.md`, 33 causas), que es un ciclo de 21,3 ms más 4,4 ms de fundido, repartido según el momento del ciclo. Medido desde fuera, en el audio del sumidero, la flecha en lista da p50 15,47 ms (`2026-11-18-hito1-externo.md`).

## Lo que no se midió

- Sonido: el sumidero es nulo, nadie oyó nada.
- Hardware real: el ciclo del grafo, el despertar de CPU y el mínimo de PipeWire de un equipo real son otros.
- El recorte inicial sigue pendiente de oído.
- La atribución de los 3 ms restantes de los 42 originales se hace por resta: no se corrió la sonda original con trazas por componente en una sola corrida. La medición de Codex que lo iba a hacer quedó con los resultados en «PENDIENTE_RESULTADOS» en la rama `codex`.
