# Corte por tecla desde el hilo de entrada (f08.049, f08.050)

Fecha: 2026-11-17. Estado: tres series reales en la VM con el núcleo detenido a propósito. El corte no depende del lazo y la tecla a generación subida queda muy por debajo del objetivo de 50 µs en percentil 99. Falta hardware real, `release` y oído. Diseño en `docs/decisiones/0053-lote-de-foco-asincrono.md` para el lote y en el propio código de `hablar_foco/entrada.rs`.

## Cómo se midió

- VM 201 (Debian, 4 vCPU compartidas), binario `target/debug`, GNOME 48.7 headless con el monitor de teclado de Mutter, PipeWire privado con sumidero nulo y eSpeak NG.
- `scripts/pruebas-corte-tecla.sh --series 3`: cada serie corre `scripts/pruebas-hablar-foco.sh --eventos 1 --opciones "--detener-nucleo-ms 2000"` con una aplicación GTK que enfoca un botón. Después de mandar la primera frase, el lazo duerme 2 s a propósito y lo avisa por la salida de error; el guion manda una tecla con el teclado virtual de Mutter (`teclado-virtual-gnome.py`, SIGUSR1: Escape y Alt+Tab) durante esa pausa.
- Cada tecla presionada corta desde el hilo de entrada (`ControlAudio::cortar` y el corte del motor de voz), sin pasar por el lazo. Las marcas: `tecla_llegada` y `generacion_subida` las escribe el adaptador del hilo de entrada; `primer_cuadro_tras_corte` la escribe el callback de audio en su propio anillo. Percentiles por rango más cercano de `blindtext diagnostico latencia`.
- La señal `KeyEvent` del monitor (firma `buuuq`) no trae hora de origen, así que la primera marca es la llegada al hilo de entrada: el instante en que el servicio llama al corte como primer tratamiento de la tecla.

## Tecla a generación subida

En microsegundos, cuatro cortes por serie (Escape, Alt y Tab de una misma ráfaga, más una repetición), tres causas completas por serie y una incompleta: los cortes de una misma ráfaga comparten un solo cuadro del callback.

- Serie 1: p50 2,9; p95 3,5; máximo 3,5.
- Serie 2: p50 3,7; p95 3,8; máximo 3,8.
- Serie 3: p50 1,9; p95 29,6; máximo 29,6.

El objetivo de f08.049 (50 µs en percentil 99 desde la tecla recibida en `hilo_entrada` a la generación subida) se cumple con margen: el peor p95 de las tres series es 29,6 µs y las otras dos quedan por debajo de 4 µs. A esto le sigue el ciclo de audio y el fundido, que ya se midieron en `docs/mediciones/2026-11-16-corte-mismo-ciclo.md`.

## Generación subida a primer cuadro tras el corte

En milisegundos, con el lazo dormido durante la pausa.

- Serie 1: p50 14,3; p95 16,2.
- Serie 2: p50 11,7; p95 14,7.
- Serie 3: p50 15,7; p95 16,1.
- Tecla a primer cuadro tras el corte (total): p50 14,3; 11,7; 15,7; p95 16,2; 14,7; 16,1.

El ciclo del grafo en la VM es de 470 cuadros a 22.050 Hz (21,3 ms): el callback dejó de entregar la frase vieja y entregó su primer cuadro nuevo dentro de un ciclo en las tres series, con el núcleo detenido. El callback descartó entre 7.900 y 9.300 muestras obsoletas por serie y no hubo cortes fallidos.

## Lo que no se midió

- Hardware real y binario `release`; la VM comparte CPU.
- Oído: el sumidero es nulo. Que el corte suene limpio queda para la prueba con auriculares.
- La hora de origen de la tecla: la señal del monitor no la trae.
- El caso de una aplicación real: la prueba usa el monitor de Mutter, el teclado virtual y una aplicación GTK de prueba.
