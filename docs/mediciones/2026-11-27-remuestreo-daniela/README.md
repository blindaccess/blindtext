# Remuestreo de Daniela en el sumidero privado

Tres repeticiones en Debian 13 con la VM 201, PipeWire 1.6.11,
ONNX Runtime 1.31.1 y Blindtext `62f6ac0`. Se usó la misma
oración en cada pase y se pusieron en cero las dos fuentes
de ruido de la voz. La aplicación negoció 22.050 Hz con el
cliente y el grafo trabajó a 48.000 Hz. En cada pase se
aceptaron y copiaron 94.464 muestras, unos 4.284 ms
a la frecuencia original.

| Serie | Cuadros estéreo capturados | Lapso entre extremos con señal | Mayor hueco entre muestras con señal |
| --- | ---: | ---: | ---: |
| 1 | 325.632 | 4.519,35 ms | 230,29 ms |
| 2 | 325.632 | 4.519,35 ms | 230,29 ms |
| 3 | 323.584 | 4.498,00 ms | 208,94 ms |

Todas las muestras fueron finitas y hubo un solo hueco de
ceros mayor a 40 ms en cada serie. Para calcular un hueco
se exigió cero exacto en ambos canales. La prueba confirma
el cambio de frecuencia y la llegada de señal al monitor.
La continuidad queda pendiente y f12.017 sigue parcial.

El grabador archivó cuadros completos y recibió TERM. El
proceso hijo seguía grabando al iniciar el cierre y devolvió
1 al recibir la señal. Por eso falló el cierre estricto del
grabador. El ensayo registró ese código y conservó los datos
de cada serie, incluidos los hashes de las capturas. Al repetir
la salida de `pw-cat` en el mismo sumidero sin lector ni Python,
TERM e INT dieron ambos código 1 después de recibir PCM.

Para reproducir el diagnóstico, el guion usa el grabador con
una línea adicional que deja visibles el indicador de señal,
el estado del hijo antes de terminarlo y su código de salida.

Resumen de capturas, trazas
y [guion de laboratorio](medir.sh). Los PCM y el guion
de diagnóstico del cierre quedaron en la copia
`/home/blindtext/blindtext-1127-remuestreo.o9ugJNH1`, con su
`target` limpio.

El 28 de noviembre se acreditó el remuestreo con un control
de tono y la comparación directa entre PCM de origen y PCM
del monitor. Esta serie conserva la evidencia de huecos
durante la síntesis. [Comparación del 28 de noviembre](../2026-11-28-remuestreo-daniela/README.md).
