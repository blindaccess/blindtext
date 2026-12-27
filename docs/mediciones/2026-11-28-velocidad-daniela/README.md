# Velocidad pedida y velocidad efectiva de Daniela High

La prueba en Debian 13, VM 201, usa ONNX Runtime 1.31.1,
dos hilos, escalas de ruido en cero y el perfil
`2,10,16,128,16`. Sobre la revisión `e9a476ae`, el banco
llama a `codificar_con_velocidad`. Calienta cada combinación
de tres frases por ocho factores y repite cada una tres
veces. Las 72 observaciones entregaron PCM.

El factor efectivo divide las muestras de referencia a
1× por las muestras del factor pedido para la misma
frase. Valores redondeados de las medianas.

| Factor pedido | Frase corta | Frase media | Frase larga |
| ---: | ---: | ---: | ---: |
| 0,50× | 0,55× | 0,61× | 0,62× |
| 0,75× | 0,83× | 0,85× | 0,88× |
| 1,00× | 1,00× | 1,00× | 1,00× |
| 1,25× | 1,14× | 1,13× | 1,13× |
| 1,50× | 1,43× | 1,33× | 1,34× |
| 2,00× | 1,74× | 1,51× | 1,51× |
| 2,50× | 1,94× | 1,67× | 1,62× |
| 3,00× | 2,20× | 1,78× | 1,70× |

La mediana del primer PCM a 3× fue de 52,44, 92,49 y
121,39 ms, de la frase corta a la larga. La duración del
PCM y la latencia se midieron en memoria. El resultado
ubica cuánto ajuste adicional haría falta en este corpus.
Para f12.035 queda probar el cambio de duración sobre
la síntesis real. Para f12.036 queda elegir el
umbral con una prueba de escucha.

## Repetición

Aplicar `sonda.patch` con `git apply --unidiff-zero` en
una copia privada de `e9a476ae`. Preparar el JSON como en
la [sonda de reposo](../2026-11-28-piper-reposo/README.md).
Con el destino de Cargo, la biblioteca, el JSON y los
dos grafos en las rutas indicadas por `target`, `ort`,
`json`, `codificador` y `decodificador`, ejecutar desde
la copia privada en Linux.

```sh
export CARGO_TARGET_DIR="$target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export ORT_DISABLE_TELEMETRY=1
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  cargo run --offline --locked --release -p infraestructura_voz --example banco_piper -- \
  "$ort" "$json" "$codificador" "$decodificador" 3 --perfil 2,10,16,128,16 > velocidad.csv
python3 -B resumir.py velocidad.csv > velocidad-resumen.csv
cargo clean --target-dir "$target"
```

Observaciones · Resumen ·
SHA-256 de las entradas.


## Comparación con eSpeak NG

eSpeak NG 1.52.0 usó `es-419` con los mismos tres textos.
El banco generó WAV mono a 22.050 Hz. A 450 palabras por
minuto, el PCM duró 155,56, 635,60 y 2.356,42 ms, de la
frase corta a la larga. A Daniela con factor 3× le
correspondieron 174,15, 731,43 y 2.484,54 ms.

A 350 palabras por minuto, eSpeak produjo 141,95 ms de
PCM para «Sí.» frente a los 155,56 ms de 450. El tramo
con señal duró 99,77 ms en ambos. Se mide desde la primera
hasta la última ventana de 5 ms cuyo RMS alcanza −40
dBFS. En cada combinación, las tres ejecuciones de eSpeak
produjeron el mismo PCM. El guion registra por separado
el largo total y el tramo con señal. Los factores son
relativos a la referencia de cada motor.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  python3 -B medir-espeak.py > espeak-velocidad.csv
```

Medición de eSpeak · Versión.

## Compresión temporal posterior

Se reutilizaron la frase y el clip a tono 100 de la
[sonda de tono](../2026-11-28-tono-daniela/README.md).
Se probó el margen residual estimado para pedir 3×
después de la aceleración del modelo. Las relaciones
temporales son 0,7333, 0,5926 y 0,5654. El factor de
tono del DSP quedó en 1. El PCM de entrada se preparó
en memoria con el tono y la velocidad originales.

Sin margen final, las seis combinaciones quedaron
entre 137 y 222 muestras por debajo de la longitud
objetivo. Al agregar el mismo relleno que informa
Rubber Band para el arranque, las seis alcanzaron el
objetivo y se recortó el exceso. Cada comparación
repitió cinco veces y obtuvo el mismo PCM. El primer
bloque requirió entre 1.536 y 1.792 muestras reales de
entrada, aproximadamente 70 a 81 ms de voz acumulada.

La frase dio 181,97 Hz antes de comprimir y entre
181,79 y 182,94 Hz después. Queda medir la compresión
con la salida por tramos a velocidad alta en el
lector y evaluar inteligibilidad y latencia antes de
acreditar f12.035.

```sh
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  python3 -B medir-compresion.py pcm/voz-100.f32le pcm/a-100.f32le \
  --salida compresion > compresion.csv
flock -o "$HOME/verificar.cerrojo" nice -n19 ionice -c3 \
  python3 -B medir-compresion.py pcm/voz-100.f32le pcm/a-100.f32le \
  --relleno-final --salida compresion-final > compresion-final.csv
```

Salida sin relleno final ·
Salida con relleno final ·
Frecuencia de la frase.
