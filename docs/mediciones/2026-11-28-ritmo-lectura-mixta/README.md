# Tamaño inicial de los tramos de Daniela en lectura mixta

Debian 13, VM 201, PipeWire privado y Daniela High con
ONNX Runtime 1.31.1. La sonda se aplicó a `9258aadb` y
usó dos hilos de inferencia, ruido cero, techo de 128
cuadros y margen de solape de 16. Cada escenario mantuvo
los mismos tiempos de entrada entre perfiles. El orden
se invirtió en la segunda pasada.

## Foco y generación de los primeros tramos

Con `--voz daniela` se compararon cuatro perfiles de
primer tramo y piso. Se midió la espera desde el foco
del botón hasta su primer cuadro con señal en el callback.

- **2/64**. 35 de 36 ventanas de habla con huecos de
  al menos 100 ms. Medianas de inicio de 133,59 y 128,15 ms.
  478 subcorridas entre las dos sesiones.
- **8/32**. 0 de 36 ventanas con huecos de ese tamaño.
  Medianas de 191,73 y 148,72 ms. 176 subcorridas.
- **10/16**. 0 de 35 ventanas con huecos de ese tamaño.
  Medianas de 146,71 y 147,68 ms. 100 subcorridas.
- **12/24**. 0 de 36 ventanas con huecos de ese tamaño.
  Medianas de 176,01 y 152,89 ms. 74 subcorridas.

El perfil 10/16 tuvo el menor p95 de inicio en las dos
pasadas, 430,91 y 360,35 ms. En ese perfil, la reserva
nominal antes del segundo tramo fue de −13,22 y −14,21 ms
en las medianas. Con 2/64 fue de −231,88 y −252,54 ms.
El ritmo confirmó tramos de 16, 32 y 64 al crecer el
PCM pendiente. Los primeros tramos fueron de hasta
10 cuadros. Las ocho alineaciones pasaron con el límite
de 10 ms y se perdieron cero marcas.

## Lectura larga en modo mixto

Con `--voz mixta`, «Decir todo» tuvo 30 segundos antes del
corte. En orden base, candidato, candidato y base se
admitieron 22, 25, 25 y 22 líneas del mismo texto. Los
callbacks registraron 264, 103, 87 y 265 subcorridas.
La bitácora cuenta líneas admitidas. El audio quedó en
el monitor privado y el diagnóstico siguió señalando
subcorridas con ambos perfiles. También hubo 4 callbacks
tardíos en la primera corrida candidata y cero en las
otras tres.

El perfil elegido se usa en las órdenes neuronales de
lectura larga del modo mixto. Quedan por medir el ritmo
en la máquina de uso habitual y el comportamiento bajo
carga sostenida.

Resumen y alineaciones, trazas de foco
y trazas mixtas.

Para reproducir el banco de foco, preparar una copia
privada de `9258aadb` en una carpeta `repo` junto con
[el guion](medir.sh) y el parche. El guion
compila un único binario, configura los cuatro perfiles
por entorno y limpia su target al terminar. Ejecutar
[auditar.py](auditar.py) indicando la carpeta de trazas y
los guiones `f12-040-auditar-marcas.py` y `medir-silencios.py`
del banco del 23 de noviembre.

Para el modo mixto, el mismo binario instrumentado se
ejecutó con `scripts/medir-texto.sh --comando hablar-foco
--modo atajos --voz mixta --intervalo-ms 850` y las rutas
de ONNX y Daniela. En la copia del conductor se cambió a
30 segundos la espera después de `decir-todo`. Para el
candidato se usó `BLINDTEXT_SONDA_TRAMOS=10,16`. Cuando
se omite, la sonda aplica el perfil base.

Las grabaciones completas quedaron en `/home/blindtext/blindtext-1128-ritmo.FICRQlaS` de la VM.

## Revisión integrada

La revisión `7bd65769`, integrada como 1.02.58, pasó los
ocho controles y las 1911 pruebas en Debian. El binario
exacto usó los modelos instalados y el perfil fijado en
el código. En GTK admitió 24 líneas en la ventana de
30 segundos, registró 94 subcorridas, cero callbacks
tardíos y cero marcas perdidas, y cerró correctamente.
Traza de la revisión exacta.
