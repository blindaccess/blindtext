# Trozo de salida de espeak: 10, 20, 40 y 60 ms (f10.020)

Fecha: 2026-11-18. VM de pruebas (Debian 13, 4 vCPU), GNOME Shell headless y PipeWire 1.6.11 con sumidero nulo. El trozo es el que se le pide a `espeak_ng_InitializeOutput` en `ffi_espeak`; ahora es configurable (`--trozo-espeak-ms`, 10 a 60, por omisión 60), con el valor validado en la preparación y sin cambiar el comportamiento si no se pide otro.

## Criterio, escrito antes de mirar las cifras

Se elige el trozo más chico que cumpla los tres:

1. estabilidad: `audio_cortes` con `subcorridas=0` y `tardios=0` en una corrida de foco de 3 minutos con focos seguidos, y sin subcorridas en la serie de flecha;
2. costo: el hilo de voz por debajo del 5 % de un núcleo en la corrida de 3 minutos;
3. ganancia: la mediana de «orden a primer pcm producido» y la de «tecla a primer cuadro audible» bajan al menos 1,0 ms respecto de 60 ms, sin empeorar el p95 de la latencia.

## Cómo se midió

- Serie de flecha por tamaño (12 flechas, 5 s entre flechas): de las horas del trabajador, `voz_primer_pcm` menos `voz_orden_tomada` por orden; y `tecla_llegada` a `primer_cuadro_audible` con las marcas internas (correlación de la fila, `analizar-medicion-externa.py --interno-blindtext`).
- Corrida de foco de 3 minutos por tamaño (`pruebas-hablar-foco.sh --eventos 400`, una aplicación que mueve el foco cada 500 ms): `audio_cortes`, `audio_callback` y la CPU.
- CPU: ticks de `/proc/<pid>/task/<tid>/stat` del hilo `hilo_voz` en una corrida corta de 60 focos (antes y después, muestreo cada segundo), y la del proceso que informa el guion (`cpu_serie`).

## Cifras

Por tamaño, orden a primer pcm producido (p50 / p95, 27 a 29 órdenes), tecla a primer cuadro audible en flecha (p50 / p95, 12 a 14 flechas), CPU del hilo de voz, CPU del proceso y estabilidad de los 3 minutos:

- 10 ms: 0,099 / 0,137 ms; 16,52 / 25,70 ms; 0,37 %; 0,70 %; subcorridas 0, tardíos 0.
- 20 ms: 0,081 / 0,179 ms; 12,97 / 40,54 ms; 0,37 %; 0,72 %; subcorridas 0, tardíos 0.
- 40 ms: 0,100 / 0,140 ms; 20,58 / 59,90 ms; 0,37 %; 0,72 %; subcorridas 0, tardíos 0.
- 60 ms: 0,107 / 0,171 ms; 12,02 / 19,07 ms; 0,39 %; 0,71 %; subcorridas 0, tardíos 0.

El callback de audio corre a 46,9 por segundo en los cuatro tamaños (es el del grafo, 470 cuadros por ciclo), y los callbacks de espeak por segundo de habla son 1000 dividido el trozo: 100 por segundo con 10 ms y 16,7 con 60 ms. El costo de CPU no cambia de forma medible.

## Elección

**Se queda en 60 ms.** Ningún tamaño más chico trae ganancia: la orden al primer pcm tarda lo mismo (0,08 a 0,11 ms, diferencias por debajo del ruido), el evento a primer cuadro audible no mejora (la p50 de una sola serie de flecha va de 12 a 20,6 ms sin tendencia por tamaño; 60 ms es el p50 y el p95 más bajos), y el trozo chico multiplica las llamadas de retorno de espeak (100 por segundo con 10 ms contra 16,7 con 60) sin bajar nada. El trozo no retrasa el primer callback: espeak entrega en cuanto tiene audio, y el tamaño solo agrupa los trozos posteriores.

El tamaño queda configurable para experimentar con otro motor o con la caché de audio de f10.023; el valor por omisión no cambia y no hace falta decisión nueva.

## Límites

- Una serie de flecha por tamaño: las diferencias de latencia de evento a primer cuadro son del tamaño del ruido entre corridas, que es justamente lo que impide ver una ganancia.
- La CPU del hilo de voz se muestreó en 38 s por tamaño; la del proceso, en los 3 minutos.
- No se probó con otra voz ni con la velocidad del usuario; el trozo se midió con la configuración por omisión de `hablar-foco`.
