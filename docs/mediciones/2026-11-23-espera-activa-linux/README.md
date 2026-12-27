# Espera activa de ONNX y cantidad de hilos en Debian

VM 201 con cuatro vCPU visibles y máscara 0–3, sobre i5-1240P.
ONNX Runtime CPU 1.31.1, ABI 31 y compilación `6af1a93`. Los bancos
entraron en serie y conservaron el mismo binario por tanda.
Huella de la biblioteca.

## CPU después de Run en MatMul

La [sonda C17](../2026-11-22-espera-activa-onnx/sonda_spinning.c) usa
un MatMul f32 de 512×512 y comprueba cada elemento. Cada modo se probó
en su proceso con dos hilos intra-op, una inferencia descartada y
12 observaciones. Se probó en orden directo y luego inverso. El reloj
de proceso mide CPU de usuario y sistema durante ambas esperas.

| Modo | CPU p50 en los primeros 20 ms, series 1 y 2 | CPU p50 en los 180 ms siguientes, series 1 y 2 |
| --- | ---: | ---: |
| Global por defecto | 20.009 / 20.008,5 µs | 180.003,5 / 180.006 µs |
| Global con espera explícita | 20.010 / 20.008 µs | 180.002,5 / 180.004 µs |
| Global con `session.intra_op.allow_spinning=0` | 20.008 / 20.008,5 µs | 180.005,5 / 180.005 µs |
| Global con `session.force_spinning_stop=1` | 20.008 / 20.009 µs | 180.005 / 180.009 µs |
| Global sin espera activa | 15,5 / 17,5 µs | 22 / 20 µs |
| Dedicado con espera activa | 20.008 / 20.009 µs | 180.002,5 / 180.005,5 µs |
| Dedicado con `session.force_spinning_stop=1` | 988,5 / 1131 µs | 21,5 / 21 µs |

Con este binario Linux, el pool global por defecto ocupó casi un núcleo
completo durante los 200 ms observados después de inferir. Las dos claves
de sesión conservan ese consumo cuando la sesión usa el pool compartido.
La espera activa en la prueba anterior de Mac se agotó en los primeros
20 ms. En Debian, las dos ventanas de MatMul cubrieron un total de
200 ms. Más abajo se mide un segundo de CPU tras las frases de Daniela.

CSV en orden directo.
CSV en orden inverso.

## Daniela High con el pool global

Fuentes de `2c08772`, perfil 2,16,32,128,16 y ruido cero. Cuatro procesos
en orden predeterminado, desactivada, desactivada, predeterminado.
Dos observaciones por largo y proceso tras el calentamiento.

| Espera | Primer PCM p50 corto, medio y largo | Factor de tiempo real p50 corto, medio y largo |
| --- | ---: | ---: |
| Por defecto | 106,58 / 116,40 / 150,39 ms | 0,545 / 0,506 / 0,403 |
| Desactivada | 103,41 / 112,59 / 147,12 ms | 0,528 / 0,490 / 0,387 |

Las cuatro observaciones por celda mantuvieron el recuento de muestras
a 22.050 Hz. El costo de la espera activa después de MatMul y este piloto
de latencia motivaron la medición de CPU después de las frases. Falta
un ensayo de corte y gasto energético en el lector. f12.024 queda parcial. En el banco de Daniela, la política fue
fija durante el proceso completo. Falta comprobar la gestión entre
frases con el recorrido real.
Datos por proceso.

## Cantidad de hilos intra-op

Ocho procesos con espera activa por defecto y los mismos tamaños, en
el orden 1, 2, 3, 4, 4, 3, 2 y 1 hilos. Una observación por largo
después de calentar en cada proceso.

| Hilos | Primer PCM p50 corto, medio y largo | Factor de tiempo real p50 corto, medio y largo |
| ---: | ---: | ---: |
| 1 | 192,48 / 204,96 / 265,97 ms | 0,984 / 0,937 / 0,987 |
| 2 | 107,40 / 116,63 / 149,71 ms | 0,554 / 0,498 / 0,393 |
| 3 | 118,59 / 125,22 / 191,67 ms | 0,648 / 0,585 / 0,477 |
| 4 | 118,29 / 127,28 / 205,62 ms | 0,751 / 0,634 / 0,571 |

Dos hilos dieron el menor primer PCM y el menor factor de tiempo real en
la VM para los tres largos. La muestra es de dos observaciones por celda
en un receptor en memoria. Falta repetir en la PC de uso con salida de
audio en tiempo real y bajo carga antes de ajustar f12.023 allí.
Restricciones de CPU visibles en el invitado.

## Reproducción

El ensayo de MatMul sigue los modos de la [tanda de Mac](../2026-11-22-espera-activa-onnx/README.md).
En Debian se enlaza `libonnxruntime.so.1` con `-Wl,-rpath,'$ORIGIN'`.
GCC con `-Werror -pedantic` rechaza un enumerador del encabezado oficial
cuando lo trata como archivo propio. Compilar la sonda con
`#include <onnxruntime_c_api.h>` y la ruta de encabezados en `-isystem`
mantiene las advertencias estrictas en el código de la sonda.
Para Daniela se ejecuta `banco_piper --perfil HILOS,16,32,128,16`
con los mismos ONNX y JSON de ruido cero. En la prueba de espera se
añade `--sin-espera-activa` en las dos corridas indicadas.

Se conservaron los CSV de cada proceso, la salida original y el guion
en `/home/blindtext/blindtext-1123-spinning.cQ7iZ1o0` en la VM.
Se retiraron el ejecutable de la sonda, el enlace a la biblioteca y
el target privado.

## CPU durante el reposo después de una frase de Daniela

Se repitieron los cuatro procesos de Daniela con el mismo perfil,
modelo, ruido cero y orden de políticas. El banco leyó los contadores
de CPU de usuario y sistema de `/proc/self/stat` inmediatamente después
de cada frase y tras dos esperas sucesivas de 200 y 800 ms. El kernel
informó 100 ticks por segundo. El receptor consumió PCM en memoria.

| Política | Mediana de CPU en 0–200 ms | Mediana de CPU en 200–1000 ms |
| --- | ---: | ---: |
| Predeterminada | 200 ms, rango 200–200 | 320 ms, rango 320–330 |
| Desactivada todo el proceso | 0 ticks | 0 ticks |

Cada política aportó 12 observaciones entre los tres largos. La
espera activa predeterminada consumió alrededor de 520 ms de CPU en
el segundo tras el último tramo. Al desactivarla, el consumo en ese
intervalo quedó por debajo de la resolución del contador. Las salidas
conservaron 8448, 28.672 y 92.928 muestras por largo. El conteo de
muestras comprueba duración y deja abierta la comparación de cada
muestra. La sonda mide CPU del proceso de síntesis y no estima energía.

Las 24 observaciones.
Instrumentación temporal del banco.

Para reproducir, aplicar `git apply --unidiff-zero sonda-posfrase.patch`
en una copia privada de `2c08772`. Repetir los cuatro procesos con el
perfil `2,16,32,128,16`, dos observaciones por largo y el archivo JSON
de ruido cero. Las filas `posfrase` salen por stderr. El target se limpió.
El guion y los archivos originales se guardaron en
`/home/blindtext/blindtext-1123-cpu-posfrase.ELSZ4KsN` en la VM.

## Foco del lector con ambas políticas

Se compilaron dos binarios aislados de 1.02.43 (`4f775b1`). En la
segunda compilación solo se sustituyó `crear_entorno` por
`crear_entorno_sin_espera_activa` en el trabajador de Piper. Ambos
usaron dos hilos y los tamaños que trae esa versión del lector.
En GNOME privado se hicieron cuatro procesos en orden predeterminada,
desactivada, desactivada y predeterminada. Se midieron ocho focos por
proceso, separados por 3,8 s, con ONNX Runtime 1.31.1 y Daniela High.

| Espera | Inicios válidos y cotejados con PCM | p50 externo | p95 externo | Subcorridas por proceso |
| --- | ---: | ---: | ---: | ---: |
| Predeterminada | 16/16 | 84,571 ms | 107,595 ms | 139 y 138 |
| Desactivada | 16/16 | 85,313 ms | 98,672 ms | 135 y 138 |

Los 32 focos superaron el mismo criterio de anclaje y silencio previo
de la [tanda de foco](../2026-11-23-foco-externo-daniela/README.md). La
diferencia de medianas fue de 0,742 ms. Los contadores de subcorridas
siguen cerca entre condiciones. La muestra es pequeña y la medición
termina en el monitor de laboratorio. La política siguió fija por
proceso. Los efectos en corte y eco, la espera activa circunscripta a
la síntesis y la confirmación en la PC de uso siguen pendientes.

Observaciones.
Detalles de la asociación.
Resumen por proceso.
Binarios y PCM.

El guion y las capturas completas quedaron en
`/home/blindtext/blindtext-1123-espera-lector.FD0FccAG` en la VM.
Se retiraron los dos binarios y el target de la prueba.

## Eco rápido con ambas políticas

Se repitió la comparación en orden predeterminada, desactivada,
desactivada y predeterminada, con 22 letras cada 83 ms por proceso.
Se aplicó el [auditor de marcas internas](../2026-11-23-corte-y-eco-daniela/f12-040-auditar-marcas.py).
La primera corrida predeterminada quedó fuera porque las marcas de
inyección y llegada no se pudieron alinear dentro de 10 ms. Se
conservaron ambas trazas. Las tres corridas alineadas confirmaron las
22 letras y encolaron su eco.

En las dos corridas sin espera activa, 11 de 42 ecos con plazo
alcanzaron el callback antes de llegar la siguiente tecla. En la
corrida válida predeterminada, lo hicieron 2 de 21. La última letra
queda fuera del denominador porque carece de tecla siguiente. Son
marcas internas del callback. La mayoría de los ecos siguió llegando
fuera de plazo y quedó una sola repetición comparativa con la política
predeterminada. Hace falta repetir antes de atribuir la diferencia
al control de espera activa.

Resumen de las tres corridas.
Huellas de los binarios.

Las capturas originales y el guion se conservan en
`/home/blindtext/blindtext-1123-espera-eco.jCMBd59k` en la VM.
Se retiraron ambos binarios de laboratorio y el target.
