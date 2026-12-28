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

Esto es lo que dice cada proyecto. No es un consejo legal.

- **eSpeak NG** y **Piper**: GPL 3 o posterior, igual que BlindText.
- **RHVoice**: LGPL 2.1 o posterior, y su motor HTS, GPL 2 o posterior. Las dos se llevan bien con la GPL 3.
- **ONNX Runtime**: MIT. Su aviso y los de terceros viajan con la biblioteca.
- **Mateo**: [Unlicense](https://github.com/RHVoice/mateo-spa), así que se puede usar y repartir sin pedir permiso. Sus
  autores piden no usarla para engañar ni para mensajes dañinos, y aclaran que un lector de pantalla puede decir
  cualquier texto. La grabó Mateo Cedillo, con Sergey Parshakov, Sound Guard y Zvonimir Ztanecic.
- **Daniela**: **no se publica con BlindText.** Sus grabaciones son de [OpenSLR SLR61](https://www.openslr.org/61/), de
  Google, con CC BY-SA 4.0, y eso no tiene problema. Pero se entrenó a partir de una voz Lessac, cuyas
  [condiciones](https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html) son solo para
  investigación y no dejan repartir el material. La [nota de licencia](../../project_data/debian/daniela/LICENCIA-DANIELA.txt)
  tiene los enlaces.
- **Otra voz de Piper**: mirá su `MODEL_CARD`, y también de qué voz partió. Piper tiene una
  [guía de licencias](https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/LICENSING.md) y una
  [lista de voces sin esa traba](https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/COMMERCIAL_USE.md). En español están
  `es_ES-davefx-medium`, `es_ES-carlfm-medium` y `es_ES-sharvard-medium`. BlindText todavía no se probó con ellas. `es_MX-ald-medium` no
  está en esa lista, porque Piper no sabe si quien habla dio su permiso.
