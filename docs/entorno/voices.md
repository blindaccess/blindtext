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

- The code of eSpeak NG, RHVoice and Piper is free. Each project has its licence, and each voice its own.
- Mateo is published with Unlicense, according to [its repository](https://github.com/RHVoice/mateo-spa).
- Daniela was trained with [OpenSLR SLR61](https://www.openslr.org/61/), under CC BY-SA 4.0. Her
  [licence note](../../project_data/debian/daniela/LICENCIA-DANIELA.txt) tells what is still to be confirmed.
- ONNX Runtime has the MIT licence.
