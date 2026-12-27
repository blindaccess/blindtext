# Las voces de BlindText

[English](voices.md)

BlindText habla con tres motores, todos libres. Se elige con `blindtext config poner voz NOMBRE`, y después
`systemctl --user restart blindtext`. Si una voz no se puede cargar, el lector lo avisa y sigue con eSpeak.

- `espeak`: [eSpeak NG](https://github.com/espeak-ng/espeak-ng). Es la que responde antes y no hay que instalar
  nada más.
- `rhvoice`: Mateo, de [RHVoice](https://github.com/RHVoice/RHVoice). Suena más natural y es liviana.
- `daniela`: Daniela, una voz neuronal de [Piper](https://github.com/OHF-Voice/piper1-gpl). Se calcula con
  [ONNX Runtime](https://github.com/microsoft/onnxruntime), en el procesador o en una placa Intel.
- `mixta`: eSpeak al navegar y Daniela al leer de corrido.

## Instalar Mateo

En la carpeta del paquete ya descomprimido, en Debian, Ubuntu o Linux Mint:

```bash
sudo apt install build-essential git pkg-config scons
```

```bash
./instalar-mateo.sh
```

Descarga y construye RHVoice en tu cuenta. En una computadora vieja tarda unos diez minutos.

## Instalar Daniela

Tiene su propio paquete, que mide si tu procesador le alcanza antes de instalarla. Los pasos están en
[instalar Daniela](instalar-daniela.md).

## Otra voz de Piper

**Hoy se puede usar otra voz solo para navegar**, junto con Daniela, que sigue leyendo de corrido. Hace falta
tener Daniela instalada. Se midió con `es_MX-ald-medium`.

1. Elegí una en el [catálogo de Piper](https://huggingface.co/rhasspy/piper-voices). Conviene una de calidad
   `medium`: las `low` usan otra frecuencia de audio y el lector no las toma. Mirá su licencia en el archivo
   `MODEL_CARD`.
2. Bajá sus dos archivos, `NOMBRE.onnx` y `NOMBRE.onnx.json`.
3. Partila en dos, para que empiece a hablar sin esperar toda la frase. El programa que lo hace es
   `split_voice_for_streaming.py`, de Piper, y necesita el entorno de Python que explica
   [instalar Daniela](instalar-daniela.md#preparación-para-transmisión):

   ```sh
   /ruta/al/entorno/bin/python split_voice_for_streaming.py NOMBRE.onnx
   ```

4. Acomodá los archivos así, con el mismo nombre en la carpeta y en los archivos:

   ```text
   NOMBRE/NOMBRE.onnx.json
   NOMBRE/transmision/NOMBRE.encoder.onnx
   NOMBRE/transmision/NOMBRE.decoder.onnx
   ```

5. Probala. Tienen que ser archivos comunes, no enlaces:

   ```sh
   blindtext lector --voz mixta --navigation-voice /ruta/a/NOMBRE
   ```

## Otra voz de RHVoice

**Todavía no se puede elegir:** el lector pide Mateo por su nombre. Las demás voces en español y en otros idiomas
están en el [catálogo de RHVoice](https://rhvoice.org/languages/). Poder elegirlas está pendiente.

## Licencias

- El código de eSpeak NG, RHVoice y Piper es libre. Cada proyecto tiene su licencia y cada voz, la suya.
- Mateo se publica con Unlicense, según [su repositorio](https://github.com/RHVoice/mateo-spa).
- Daniela se entrenó con [OpenSLR SLR61](https://www.openslr.org/61/), con licencia CC BY-SA 4.0. Su
  [nota de licencia](../../project_data/debian/daniela/LICENCIA-DANIELA.txt) cuenta lo que falta confirmar.
- ONNX Runtime tiene licencia MIT.
