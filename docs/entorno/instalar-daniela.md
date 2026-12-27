# Instalar la voz Daniela High

Desde la raíz del repositorio, ejecutá este comando con tu usuario habitual.

```sh
scripts/install-daniela.sh
```

Este paso requiere Bash, curl, Python 3, `sha256sum` y las utilidades habituales de Debian.
Descarga aproximadamente 114 MB por HTTPS. Cada archivo tiene un plazo de conexión de 15 segundos,
un máximo total de 600 segundos y un límite de tamaño que se aplica durante la descarga.

## Archivos y destino

Se instala el par en `$XDG_DATA_HOME/blindtext/voces/es_AR-daniela-high` cuando
`XDG_DATA_HOME` es una ruta absoluta. En los demás casos se usa
`$HOME/.local/share/blindtext/voces/es_AR-daniela-high`.

Ambos archivos provienen de la revisión
`375a0fe641dea077c2a47b4e9a056d6da521eed3`. [Directorio de Daniela High en Hugging Face](https://huggingface.co/rhasspy/piper-voices/tree/375a0fe641dea077c2a47b4e9a056d6da521eed3/es/es_AR/daniela/high).

- `es_AR-daniela-high.onnx`, 114 199 011 bytes, SHA-256
  `7ceb1fc0dab349418c5b54a639ae9ee595212d7c9ea422220d8419163d5cc985`.
- `es_AR-daniela-high.onnx.json`, 7248 bytes, SHA-256
  `aedbf69647e1d754c62ecf8e0366ca5f16af3e768e3c6b5329af6eb6bde3852b`.

Después de verificar ambos archivos, el instalador publica su carpeta en un único renombrado
exclusivo. En Linux hacen falta una libc y un sistema de archivos que admitan `renameat2`.
Ante un error limpia la descarga temporal y conserva cualquier destino previo. Una terminación forzada como `SIGKILL`
puede dejar una carpeta temporal oculta al lado del destino.

## Preparación para transmisión

En Debian 13 usá CPython 3.13 y el paquete `python3-venv` para preparar el entorno.
El archivo de requisitos fija las versiones y SHA-256 de las ruedas de x86_64 y aarch64.
Se verificaron las descargas y la selección de ambas arquitecturas con pip.
Requisitos de Debian 13.

```sh
python3 -m venv /ruta/al/entorno
/ruta/al/entorno/bin/python -Im pip install --only-binary=:all: --require-hashes \
  -r docs/entorno/daniela-transmision-debian13.txt
```

Guardá el archivo externo `split_voice_for_streaming.py` del commit
`74ac24e7e8e2e57a5e1fada5505c74e3d9c1843a` de Piper. El instalador verifica sus 3821 bytes y
el SHA-256 `dce790cc8d892b7fee61d5b291f3cb2fe656a0d9edd54a67d80a15c30f7562dd`.
[Archivo fijado en Piper](https://raw.githubusercontent.com/OHF-Voice/piper1-gpl/74ac24e7e8e2e57a5e1fada5505c74e3d9c1843a/src/piper/split_voice_for_streaming.py).

Con la voz ya instalada, ejecutá este comando desde el repositorio.

```sh
/ruta/al/entorno/bin/python -BEs scripts/split-daniela.py /ruta/a/split_voice_for_streaming.py
```

El comando usa una copia verificada del ONNX original. Ejecuta el divisor con un plazo de
120 segundos y un máximo de 128 MiB por archivo. Publica
`es_AR-daniela-high.encoder.onnx` y `es_AR-daniela-high.decoder.onnx` juntos, dentro de
`transmision` en la carpeta de la voz. Valida ambos grafos con ONNX, verifica que sus pesos
estén dentro de cada archivo y comprueba su tensor común `z`. Los archivos instalados en el
primer paso y cualquier destino de transmisión previo se conservan. El paso de división usa
los archivos locales y el entorno ya preparado.

El decodificador así partido funciona, pero es lento en una placa de video. Este comando lo
reescribe con operaciones en dos dimensiones: la voz es la misma y también el procesador la
calcula más rápido. El paquete de Daniela ya lo trae así.

```sh
python3 scripts/flatten-daniela-decoder.py ENTRADA SALIDA
```

`ENTRADA` es `es_AR-daniela-high.decoder.onnx` y `SALIDA` es el archivo nuevo. Copialo después
sobre el original.

## Voz mixta

Para usar eSpeak al navegar y Daniela al ejecutar «Decir todo»,
iniciá el lector con esta opción.

```sh
blindtext lector --voz mixta
```

Para guardar esa elección, ejecutá `blindtext config poner voz mixta`
y reiniciá el lector. Se aplican las mismas rutas de Daniela
y de ONNX Runtime indicadas arriba. Si Daniela no se puede
cargar, el lector lo anuncia y usa eSpeak.

### Otra voz neuronal para navegar

Con `--navigation-voice CARPETA` la voz mixta usa una segunda voz de Piper
en lugar de eSpeak al navegar. Conviene una voz de calidad media, que
empieza a sonar antes que Daniela. La carpeta y sus archivos llevan el
mismo nombre y la misma organización que los de Daniela.
[Decisión 0119](../decisiones/0119-neural-voice-for-navigation.md).

```sh
blindtext lector --voz mixta --navigation-voice /ruta/a/NOMBRE
```

## Elección automática del dispositivo

El instalador del paquete mide Daniela en el procesador y, si está el
complemento de OpenVINO, también en los dispositivos Intel del equipo.
Guarda el más rápido en la preferencia `daniela-device`. Si la voz tarda
más de 60 ms en empezar, deja la voz mixta y lo avisa. En un procesador
i5-1240P empieza a los 92 a 100 ms en las frases de navegación, así que ahí
queda la mixta. Para oír a Daniela también al navegar, ejecutá
`blindtext config set voz daniela`.

Al iniciar cada sesión, el servicio `blindtext-voice-check` compara la voz,
los controladores y el equipo con la última medición. Solo vuelve a medir
si algo cambió. La medición no suena y ocupa el procesador unos dos minutos
por dispositivo. El lector usa el resultado desde su próximo arranque.

Para medir de nuevo cuando quieras:

```sh
python3 ~/.local/lib/blindtext/daniela/choose-daniela-device.py
```

Con `--choose-voice` el comando también vuelve a elegir quién habla al
navegar. La comprobación automática no toca esa elección.

Para apagar la comprobación automática:

```sh
systemctl --user disable blindtext-voice-check.service
```

## Placa de video Intel

En una Iris Xe la voz de una frase de navegación empieza a los 27 a 38 ms.
Daniela usa 0,19 segundos de procesador por cada segundo de voz, en vez de 0,71.
[Medición](../mediciones/2026-12-24-iris-xe/README.md).

Debian 13 no trae el controlador que hace falta. Se probó con estos paquetes,
que publica Intel:

- De [compute-runtime 26.44.40734.8](https://github.com/intel/compute-runtime/releases/tag/26.44.40734.8):
  `intel-opencl-icd`, `libze-intel-gpu1` y `libigdgmm12`.
- De [intel-graphics-compiler 2.43.9](https://github.com/intel/intel-graphics-compiler/releases/tag/v2.43.9):
  `intel-igc-core-2` e `intel-igc-opencl-2`.

Con Daniela ya instalada:

1. Instalá `ocl-icd-libopencl1`, que sí está en Debian. Después, desde una
   carpeta que tenga solo esos cinco archivos, instalá el controlador:

   ```sh
   sudo apt install ocl-icd-libopencl1
   ```

   ```sh
   sudo dpkg -i ./*.deb
   ```

2. Descargá `onnxruntime_ep_openvino-1.9.0-py3-none-manylinux_2_28_x86_64.whl` de
   [PyPI](https://pypi.org/project/onnxruntime-ep-openvino/1.9.0/) e instalalo
   desde la raíz del repositorio. El guion comprueba su SHA-256:

   ```sh
   python3 scripts/install-openvino.py RUTA_WHEEL
   ```

3. Medí de nuevo y dejá que elija el dispositivo y la voz:

   ```sh
   python3 ~/.local/lib/blindtext/daniela/choose-daniela-device.py --choose-voice
   ```

4. Reiniciá el lector con `systemctl --user restart blindtext`.

La prueba se hizo en un contenedor sin escritorio. Si la placa falla, Daniela
sigue en el procesador.

## Ajuste de tono

`--tono-daniela` admite de 80 a 125 por ciento del tono
original. Si se omite o se indica 100, el lector usa el
PCM original.

Para usar otro valor hace falta la biblioteca Rubber Band.
La agrega el instalador del lector. Si la tenés que instalar
a mano, el paquete depende de la distribución:

- Debian 13: `librubberband2`.
- Ubuntu 26.04: `librubberband3`.
- Fedora: `rubberband-libs`.
- Arch Linux: `rubberband`.

```sh
blindtext lector --voz daniela --tono-daniela 115
```

El ajuste de tono por sí solo conserva la duración. Se aplica a Daniela,
incluidos los clips de eco cuando se usa esa voz. En modo
mixto se aplica durante Decir todo. Si el lector no puede
inicializar el ajuste solicitado, usa el respaldo de
eSpeak.

## Velocidad y duración

La preferencia `velocidad` cambia todas las voces, también Daniela
([configuración](configuracion.md#velocidad)). Por encima de su
velocidad normal, su modelo recibe la mitad del aumento y el resto
se logra acortando el audio. Para acortarlo hace falta
[Rubber Band](#ajuste-de-tono). Sin esa biblioteca, solo
acelera el modelo.

Las opciones que siguen mandan sobre esa preferencia.

`--velocidad-daniela` admite de 50 a 300. El valor 100 usa
la escala del modelo. La velocidad efectiva depende de la
frase. El parámetro se aplica a la síntesis de Daniela.

`--duracion-daniela` admite de 55 a 150 por ciento de la
duración del audio que produce Daniela. Por debajo de 100
acorta el PCM. Por encima de 100 lo alarga. Se aplica
también a los clips de Daniela y requiere Rubber Band
para valores distintos de 100. El anillo redondea al cuadro
de 256 muestras más cercano, al menos uno por orden con
audio.

```sh
blindtext lector --voz daniela --velocidad-daniela 300 --duracion-daniela 59
```

Es posible combinar la duración con `--tono-daniela`.
En modo mixto los parámetros afectan a Daniela durante
Decir todo y eSpeak conserva sus ajustes de navegación.

## Umbral de velocidad para eSpeak

`--umbral-espeak-daniela` admite de 50 a 300. Si la
velocidad nominal de Daniela supera ese valor, el lector
arranca con eSpeak para esa sesión. Con valores iguales
conserva la voz elegida. El ajuste también se puede usar
en modo mixto. Cuando se supera el umbral, eSpeak queda a
cargo de la navegación y de Decir todo.

```sh
blindtext lector --voz daniela --velocidad-daniela 300 --umbral-espeak-daniela 250
```

El lector calcula la velocidad de eSpeak en palabras por
minuto, tomando 175 como el 100 % y respetando el rango
de 80 a 450. La opción viene desactivada y elegir
`--voz espeak` directamente conserva sus ajustes habituales.
La velocidad nominal y la duración acústica dependen de
cada motor y de la frase.

## Bloqueo optativo de los modelos

El lector puede mantener residentes los grafos de Daniela
durante la sesión. Usá la opción `--bloquear-pesos-daniela`
con `--voz daniela` o `--voz mixta`.

```sh
blindtext lector --voz daniela --bloquear-pesos-daniela
```

Consultá con `prlimit --memlock` cuánto puede bloquear el
proceso. La prueba con Daniela High requirió unos 110 MiB
para los dos grafos. Si el kernel rechaza el bloqueo, el
lector avisa y usa eSpeak.

## Paquete de audio para el eco

Con la voz partida y ONNX Runtime instalado, podés generar un
paquete local de clips. [Generación del paquete](../../crates/end_to_end_tests/examples/package_daniela/README.md).

Para usarlo, indicá su carpeta absoluta al iniciar el lector.

```sh
blindtext lector --voz daniela --paquete-daniela /ruta/al/paquete
```

El lector valida los tres archivos al arrancar. Usa los clips
disponibles para el eco de caracteres escritos y sintetiza el
resto del texto con Daniela. Si la carpeta resulta inválida, el
lector escribe el diagnóstico del paquete y sigue sintetizando.

## Prueba local sin red

```sh
scripts/install-daniela-tests.sh
```

La prueba usa una copia con archivos pequeños y un sustituto de curl. Comprueba la ruta fijada,
los límites de descarga, SHA-256 incorrecto, descarga truncada, exceso de tamaño, tiempo agotado,
limpieza de temporales y conservación de destinos existentes, incluso ante un conflicto durante
la instalación. Para verificar la transferencia real a Hugging Face hace falta ejecutar el
instalador con conexión.

La preparación para transmisión también tiene una prueba sin red. Usá el mismo entorno de
Python con ONNX.

```sh
/ruta/al/entorno/bin/python -BEs scripts/split-daniela-tests.py
```

La prueba genera grafos ONNX pequeños en un proceso aparte. Comprueba la preparación completa,
la integridad de los archivos de entrada, el plazo, el estado de salida del divisor, los grafos
incompletos o inválidos y la preservación de un destino creado durante la operación.

## Variantes publicadas de Daniela

El catálogo de Piper solo lista la variante `high` en la carpeta de
Daniela Argentina, tanto en la revisión fijada como en la rama consultada
el 26 de noviembre de 2026. Por eso la voz de calidad media para navegar
(f12.042) es de otro hablante.
[Medición](../mediciones/2026-12-23-navigation-voice/README.md).
[Catálogo fijado](https://huggingface.co/rhasspy/piper-voices/tree/375a0fe641dea077c2a47b4e9a056d6da521eed3/es/es_AR/daniela).
[Catálogo actual](https://huggingface.co/rhasspy/piper-voices/tree/main/es/es_AR/daniela).

## Procedencia y licencia declarada

OpenSLR publica el conjunto argentino SLR61 con copyright de Google de 2018 y 2019 y
licencia CC BY-SA 4.0. La tarjeta de Daniela atribuye el entrenamiento a larcanio.
[OpenSLR SLR61](https://www.openslr.org/61/) ·
[Tarjeta fijada de Daniela](https://huggingface.co/rhasspy/piper-voices/blob/375a0fe641dea077c2a47b4e9a056d6da521eed3/es/es_AR/daniela/high/MODEL_CARD).

El entrenador enlaza el checkpoint de Lessac High del que partió. La tarjeta de Lessac enlaza
el acuerdo de investigación de Blizzard 2013 para los materiales de origen. La licencia
independiente de los pesos distribuidos de Daniela sigue pendiente de aclaración en f12.038.
[Registro del entrenamiento](https://huggingface.co/larcanio/piper-voices/blob/ff6371645fad20f81f2dfffbb8a5bfa4da1cf36a/README.md) ·
[Tarjeta de Lessac High](https://huggingface.co/rhasspy/piper-voices/blob/v1.0.0/en/en_US/lessac/high/MODEL_CARD) ·
[Acuerdo para los materiales de Blizzard 2013](https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html).

The publisher's [README at the pinned revision](https://huggingface.co/rhasspy/piper-voices/blob/375a0fe641dea077c2a47b4e9a056d6da521eed3/README.md)
declares MIT in its repository metadata. The Daniela-specific card assigns
CC BY-SA 4.0 to the dataset. The Lessac source-material agreement covers
research use. The packaged notice records these separate declarations.
Confirmation covering the fine-tuned weights remains open.
