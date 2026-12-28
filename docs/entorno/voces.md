# Las voces de BlindText

[English](voices.md)

**Para agregar una voz, dejá su archivo en la carpeta `BlindText` de tu carpeta personal y apretá Insert+0.** No hay
que abrirlo, instalar nada ni usar la terminal.

- Insert+0 pasa a la voz siguiente, y esa voz dice su nombre. Después de la última vuelve eSpeak.
- Si a una voz le falta algo, el lector dice qué le falta y sigue con la que tenías.
- Si una voz no se puede cargar, el lector lo avisa y habla con eSpeak.

## Cuáles se pueden usar

- **eSpeak NG**: ya viene. Es la que responde antes.
- **[RHVoice](https://rhvoice.org/languages/)**: suena más natural y es liviana, también en computadoras viejas. Se
  baja un archivo `.zip` por voz. El idioma español viene con BlindText; para otro, bajá también el `.zip` del
  idioma. [Mateo](https://github.com/RHVoice/mateo-spa/releases) es la voz en español latinoamericano.
- **[Piper](https://huggingface.co/rhasspy/piper-voices/tree/main/es)**: voces neuronales, que piden una
  computadora más nueva. Se bajan dos archivos por voz, `NOMBRE.onnx` y `NOMBRE.onnx.json`. Sirven las de calidad
  `medium` y `high`. Las `low` no se probaron, y las `x_low` no sirven. Si una voz tiene varios hablantes, cada uno aparece como una voz.
- **Daniela**: tiene su propio paquete, que mide si tu procesador le alcanza y puede usar una placa Intel. Los pasos
  están en [instalar Daniela](instalar-daniela.md).

Se probaron con el lector: Mateo, `es_ES-davefx-medium`, `es_ES-sharvard-medium` y `es_MX-ald-medium`.

## Elegir desde la terminal

```bash
blindtext config poner voz Mateo
```

```bash
systemctl --user restart blindtext
```

El nombre es el que dice la voz al elegirla. También están `espeak`, `rhvoice`, `daniela` y `mixta`, que navega con
eSpeak y lee de corrido con Daniela.

Con `mixta` se puede navegar con otra voz de Piper en vez de eSpeak. Eso todavía pide una voz partida en dos:
`blindtext lector --voz mixta --navigation-voice /ruta/a/NOMBRE`.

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
  `es_ES-davefx-medium`, `es_ES-carlfm-medium` y `es_ES-sharvard-medium`.  `es_MX-ald-medium` no
  está en esa lista, porque Piper no sabe si quien habla dio su permiso.
