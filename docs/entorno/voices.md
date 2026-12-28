# The voices of BlindText

[Español](voces.md)

**To add a voice, leave its file in the `BlindText` folder of your home folder and press Insert+0.** There is
nothing to unpack or install, and no need of the terminal.

- Insert+0 goes to the next voice, and that voice says its name. After the last one comes eSpeak again.
- If a voice lacks something, the reader says what, and goes on with the one that you had.
- If a voice cannot be loaded, the reader says so and speaks with eSpeak.

## Which ones can be used

- **eSpeak NG**: it is already there. It answers first.
- **[RHVoice](https://rhvoice.org/languages/)**: it sounds more natural and is light, also on old computers. Each
  voice is one `.zip` file. Spanish comes with BlindText; for another language, download its `.zip` too.
  [Mateo](https://github.com/RHVoice/mateo-spa/releases) is the voice in Latin American Spanish.
- **[Piper](https://huggingface.co/rhasspy/piper-voices)**: neural voices, which need a newer computer. Each voice
  is two files, `NAME.onnx` and `NAME.onnx.json`. The ones of `medium` and `high` quality work. The `low`
  ones were not tried, and the `x_low` ones do not work. If a voice has several speakers, each one is a voice.
- **Daniela**: she has a package of her own, which measures if your processor is enough and can use an Intel card.
  The steps are in [the guide of Daniela](instalar-daniela.md), in Spanish.

These were tried with the reader: Mateo, `es_ES-davefx-medium`, `es_ES-sharvard-medium` and `es_MX-ald-medium`.

## Choosing from the terminal

```bash
blindtext config set voice Mateo
```

```bash
systemctl --user restart blindtext
```

The name is the one that the voice says when it is chosen. There are also `espeak`, `rhvoice`, `daniela` and
`mixta`, which navigates with eSpeak and reads aloud with Daniela.

With `mixta` another Piper voice can navigate in the place of eSpeak. That still needs a voice split in two:
`blindtext lector --voz mixta --navigation-voice /path/to/NAME`.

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
  there are `es_ES-davefx-medium`, `es_ES-carlfm-medium` and `es_ES-sharvard-medium`.
  `es_MX-ald-medium` is not in that list, because Piper does not know whether its speaker agreed.
