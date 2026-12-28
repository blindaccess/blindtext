# The voices of BlindText

[Español](voces.md)

BlindText speaks with three free engines. Choose one with `blindtext config set voice NAME`, and then
`systemctl --user restart blindtext`. If a voice cannot be loaded, the reader says so and goes on with eSpeak.

- `espeak`: [eSpeak NG](https://github.com/espeak-ng/espeak-ng). It answers first, and nothing else has to be
  installed.
- `rhvoice`: Mateo, of [RHVoice](https://github.com/RHVoice/RHVoice). It sounds more natural and is light.
- `daniela`: Daniela, a neural voice of [Piper](https://github.com/OHF-Voice/piper1-gpl). It runs on
  [ONNX Runtime](https://github.com/microsoft/onnxruntime), on the processor or on an Intel card.
- `mixed`: eSpeak to navigate and Daniela to read aloud.

## Installing Mateo

In the folder of the unpacked package, on Debian, Ubuntu or Linux Mint:

```bash
sudo apt install build-essential git pkg-config scons
```

```bash
./instalar-mateo.sh
```

It downloads and builds RHVoice in your account. On an old computer it takes some ten minutes.

## Installing Daniela

She has a package of her own, which measures if your processor is enough before installing her. The steps are in
[the guide of Daniela](instalar-daniela.md), in Spanish.

## Another voice of Piper

**Today another voice can only be used to navigate**, together with Daniela, who still reads aloud. Daniela has
to be installed. It was measured with `es_MX-ald-medium`.

1. Choose one in the [catalogue of Piper](https://huggingface.co/rhasspy/piper-voices). One of `medium` quality is
   best: the `low` ones have another audio rate and the reader does not take them. Read its licence in the file
   `MODEL_CARD`.
2. Download its two files, `NAME.onnx` and `NAME.onnx.json`.
3. Split it in two, so that it starts to speak without waiting for the whole phrase. The program is
   `split_voice_for_streaming.py`, of Piper, and it needs the Python environment that the
   [guide of Daniela](instalar-daniela.md#preparación-para-transmisión) explains:

   ```sh
   /path/to/environment/bin/python split_voice_for_streaming.py NAME.onnx
   ```

4. Place the files like this, with the same name in the folder and in the files:

   ```text
   NAME/NAME.onnx.json
   NAME/transmision/NAME.encoder.onnx
   NAME/transmision/NAME.decoder.onnx
   ```

5. Try it. They have to be regular files, not links:

   ```sh
   blindtext lector --voz mixta --navigation-voice /path/to/NAME
   ```

## Another voice of RHVoice

**It cannot be chosen yet:** the reader asks for Mateo by name. The other voices are in the
[catalogue of RHVoice](https://rhvoice.org/languages/). Choosing them is pending.

## Licences

This is what each project says. It is not legal advice.

- **eSpeak NG** and **Piper**: GPL 3 or later, like BlindText.
- **RHVoice**: LGPL 2.1 or later, and its HTS engine, GPL 2 or later. Both are compatible with GPL 3.
- **ONNX Runtime**: MIT. Its notice and those of third parties travel with the library.
- **Mateo**: [Unlicense](https://github.com/RHVoice/mateo-spa), so it can be used and shared without asking. Its authors
  ask not to use it to deceive or for harmful messages, and say that a screen reader may speak any text. Mateo Cedillo
  recorded it, with Sergey Parshakov, Sound Guard and Zvonimir Ztanecic.
- **Daniela**: **she is not published with BlindText.** Her recordings are from
  [OpenSLR SLR61](https://www.openslr.org/61/), by Google, under CC BY-SA 4.0, which is no problem. But she was trained from
  a Lessac voice, whose [terms](https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html) are only
  for research and do not allow sharing the material. The
  [licence note](../../project_data/debian/daniela/LICENCIA-DANIELA.txt) has the links.
- **Another voice of Piper**: read its `MODEL_CARD`, and also which voice it came from. Piper has a
  [licensing guide](https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/LICENSING.md) and a
  [list of voices without that limit](https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/COMMERCIAL_USE.md). In Spanish
  there are `es_ES-davefx-medium`, `es_ES-carlfm-medium` and `es_ES-sharvard-medium`. BlindText has not been tried with them
  yet. `es_MX-ald-medium` is not in that list, because Piper does not know whether its speaker agreed.
