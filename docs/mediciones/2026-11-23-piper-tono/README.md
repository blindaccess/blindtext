# Sonda de tono y duración de Daniela High en macOS arm64

El ensayo abre con ONNX Runtime oficial 1.31.1 los dos grafos partidos de Daniela y decodifica dos frases de prueba. Cada frase se genera una vez y el mismo PCM se usa como control y como entrada a los dos perfiles de Rubber Band. También se ensaya un seno de 220 Hz y un segundo. El ensayo corre en memoria con 22.050 Hz mono y sin PipeWire, lectura de texto, altavoces ni instalación global.

## Reproducir

Guardá estos archivos en un directorio de laboratorio. Conservá la ubicación relativa al código fuente al compilar. En las órdenes, `laboratorio` es la ruta absoluta al directorio, `ort` es la ruta al directorio que contiene el encabezado y la biblioteca oficiales de ORT, y `voz` es la carpeta de Daniela High con el JSON y los dos ONNX en `transmision`.

```sh
curl --fail --location --output "$laboratorio/rubberband-3.3.0.tar.bz2" \
  https://www.breakfastquay.com/files/releases/rubberband-3.3.0.tar.bz2
shasum -a 256 "$laboratorio/rubberband-3.3.0.tar.bz2"
tar -xjf "$laboratorio/rubberband-3.3.0.tar.bz2" -C "$laboratorio"
clang++ -O2 -std=c++11 -dynamiclib \
  "$laboratorio/rubberband-3.3.0/single/RubberBandSingle.cpp" \
  -framework Accelerate -o "$laboratorio/librubberband.3.3.0.dylib"
clang -O2 -std=c11 -Wall -Wextra -Werror -I "$ort" \
  -I "$laboratorio/rubberband-3.3.0" "$laboratorio/probe.c" \
  "$laboratorio/librubberband.3.3.0.dylib" -o "$laboratorio/probe"
python3 "$laboratorio/repetir.py" "$ort/libonnxruntime.1.31.1.dylib" "$voz"
```

SHA-256 de la fuente `d9ef89e2b8ef9f85b13ac3c2faec30e20acf2c9f3a9c8c45ce637f2bc95e576c`.
SHA-256 del codificador `84db6e08a2b5c7f37f7816e1ca01462c25d00c2e9bf2beef97e4d4bf58a94468`, del decodificador `66d1d491a2539911c4ba7fef1c68a8acb58d185e88f2d69481a44d49b397c87a` y del dylib de ORT `f8b06155feece624e55e49124340eea279da812529ae6fbc46a9f2be9c9cad2e`.

## Método

- API C con R2, tiempo real, ventana corta, mono, sin trabajadores y máximo de 256 muestras por proceso. Ajustes de tono y tiempo, respectivamente, 1,25 y 1 para tono, y 1 y 1,5 para duración. El control usa el PCM de entrada. El campo `natural_output` cuenta las muestras tras descartar el retraso inicial de salida que informa Rubber Band. `kept` cuenta el prefijo de longitud objetivo `round(entrada × relación de tiempo)`. El ensayo verifica que puede alcanzar esa longitud y deja visible el excedente. Cada frase se infiere con las escalas oficiales, que incluyen ruido y producen tamaños variables entre ejecuciones.
- F0 es la mediana de los máximos de autocorrelación normalizada por ventana de 768 muestras con avance de 384. Se busca un máximo local en retardos de 37 a 159 muestras, se descartan ventanas de baja energía o sin correlación mínima (0,72 voz y 0,90 tono), se elige el primer máximo dentro del 93 % del mejor y se interpola parabólicamente. Es una estimación acústica, sin una evaluación perceptiva de timbre o inteligibilidad.
- Los percentiles usan 50 instancias por perfil y frase. El reloj de pared monotónico de alta resolución mide por separado la construcción y el intervalo desde comenzar a alimentar ceros de preparación hasta recuperar la primera muestra compensada cuya magnitud llega a 0,001. La entrada ya reside en memoria. `first_input` indica cuántas muestras de entrada real se habían entregado en bloques de 256 para entonces. Para el control se informa el primer bloque que contiene señal en el mismo umbral y se registra cero trabajo DSP por definición. El tiempo de abrir ambos ONNX es una observación separada e incluye el cargador dinámico y la creación de sus sesiones.
- El corte deja el DSP con salida anterior disponible, sin drenarla, y hace `reset`. La misma orden nueva se procesa también en una instancia limpia. Se valida igualdad bit a bit entre ambos PCM de salida. Esta prueba confirma el descarte en el DSP. La vigencia de generación, aceptación parcial en el SPSC y fundido pertenecen a una integración posterior.
- El log es de macOS arm64. El código agregado de upstream usa FFT vDSP y el remuestreador propio. Debian 13 empaqueta 3.3.0 con FFTW y libsamplerate, de modo que la medición de arranque y buffering se debe repetir con esa compilación y con decodificación por tramos.

[Fuente de Rubber Band 3.3.0](https://www.breakfastquay.com/files/releases/) · [API C 3.3.0](https://raw.githubusercontent.com/breakfastquay/rubberband/v3.3.0/rubberband/rubberband-c.h) · [Notas de integración](https://www.breakfastquay.com/rubberband/integration.html) · [Paquete de Debian 13](https://packages.debian.org/trixie/librubberband2).

## Repetición en Debian x86-64

VM 201, ONNX Runtime 1.31.1 y el paquete instalado
`librubberband2:amd64 3.3.0+dfsg-2+b3`. La sonda usa
`clock_gettime(CLOCK_MONOTONIC)` en ambos sistemas. Mismo PCM por
frase dentro de cada comparación. La entrada del DSP ya está en
memoria al iniciar el reloj.

| Frase | F0 original | F0 con relación 1,25 | Entrada real antes de primera señal |
| --- | ---: | ---: | ---: |
| La ventana está abierta | 181,46 Hz | 227,46 Hz | 1536 muestras |
| Sí | 180,40 Hz | 222,76 Hz | 1024 muestras |

La salida de tono se recortó al mismo número de muestras de entrada.
Al estirar 1,5 veces, el F0 estimado quedó en 181,39 y 178,93 Hz.
El primer audio procesado tuvo p95 de DSP de 0,396 y 0,227 ms,
respectivamente, para el cambio de tono. También requirió acumular
unos 70 y 46 ms de PCM previo. El costo de crear una instancia alcanzó
p95 de 2,44 ms. Tras restablecer el DSP, la orden siguiente entregó
PCM idéntico al de una instancia nueva en las dos frases.

El ajuste se ha probado en el laboratorio. f12.019 sigue pendiente de
integrar en la síntesis por tramos, con presupuesto de primer audio,
corte del anillo de salida y prueba de escucha.
Salida de la sonda.
Identidad de bibliotecas.

Con los encabezados de ORT en `$ort` y las fuentes de Rubber Band
descomprimidas como en la receta anterior, compilar en Debian con el
paquete binario instalado.

```sh
cc -O2 -std=c11 -Wall -Wextra -Werror -isystem "$ort" \
  -I "$laboratorio/rubberband-3.3.0" "$laboratorio/probe.c" \
  /usr/lib/x86_64-linux-gnu/librubberband.so.2 -ldl -lm -o "$laboratorio/probe"
python3 -B "$laboratorio/repetir.py" "$ort/libonnxruntime.so.1.31.1" "$voz"
```
