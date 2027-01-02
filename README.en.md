<div align="center">

# BlindText

**A fast and light screen reader for Linux, written in Rust.**

![Linux](https://img.shields.io/badge/Linux-Wayland%20and%20X11-informational)
![Debian 13](https://img.shields.io/badge/Debian-13-a80030)
![Rust](https://img.shields.io/badge/Rust-1.101-orange)
![GPL 3 license](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status: in development](https://img.shields.io/badge/status-in%20development-yellow)

[Español](README.md) · [Install](#-install) · [Measurements](#-measurements) · [Report a problem](https://github.com/blindaccess/blindtext/issues)

</div>

## 👋 What this is

I am a junior developer from Argentina, and I am blind. I make BlindText on my own, with the help of Claude on a
20 dollar account. The project began on 5 August 2026. It goes slowly, but it moves forward, and the faults that
are found get corrected.

I do not want to compete with anyone. I want a reader that is as fast and smooth as possible, so that
people who are blind or have low vision can use Linux.

## 🧭 Honestly

- **It has faults.** More will surely show up when more people use it.
- **It needs polish.** It was mostly tried in a virtual machine and on two old laptops.
- **An AI wrote nearly all the code**: Claude and, in part, Codex, which also audited it. It has some 2,800
  automatic tests, but they do not replace real use.
- **I cannot check how things look.** If something looks wrong, here or in the program, I am sorry. Tell me
  and I will fix it.
- **If you depend on a screen reader, do not remove Orca.** Always keep it at hand.

If something fails or goes silent, [please report it](https://github.com/blindaccess/blindtext/issues).

## ✨ What it does today

- Reads the focus, what you type, menus, lists, tables, terminals, alerts and notifications.
- Moves through pages in Firefox and Chromium by headings, links, fields and tables.
- Reads Thunderbird, LibreOffice Writer and VS Code in the cases that were tried.
- Control silences the voice, and Control again goes on from there.
- Voices: [eSpeak NG](https://github.com/espeak-ng/espeak-ng) and the ones of
  [RHVoice](https://github.com/RHVoice/RHVoice) and [Piper](https://github.com/OHF-Voice/piper1-gpl), which run on
  [ONNX Runtime](https://github.com/microsoft/onnxruntime). Download one, leave it in the `BlindText` folder and
  choose it with Insert+0.
- Speaks on the screen that asks for the password: GDM, SDDM, greetd and Linux Mint.
- Speaks Spanish and English, with Insert or Caps Lock as the reader key.

**Desktops:** GNOME, Plasma, Cinnamon and Xfce. The reader works in Sway and Hyprland too, but the installer
does not cover them yet.

**Missing:** braille, mathematics, more languages, and more hours of use with other people and computers.

## 📦 Install

[**Download BlindText**](https://github.com/blindaccess/blindtext/releases/latest), for 64-bit Debian 13, Ubuntu 26.04
and Linux Mint 27.

1. Download the file that ends in `.tar.gz` and unpack it.
2. Open a terminal in that folder, with Orca reading.
3. Type `./instalar.sh` and press Enter. If a package is missing, it asks for your password.
4. In Cinnamon and Xfce, restart the computer at the end.

To go back, `./desinstalar.sh`: it leaves Orca as it was before you installed. If Orca was on, BlindText is not
stopped until Orca starts and stays open for a few seconds. If it was off, it is not turned on, and you are told.
If you depend on speech, first press Alt+F2, type `orca --replace` and check that you hear it. The installer speaks
Spanish.

In Fedora 45 and Arch Linux, the package is built on a computer with that system and Rust:

```bash
sh scripts/package-linux.sh --sin-voces
```

That package speaks with eSpeak. For it to bring also what the voices of RHVoice and Piper need, first
[prepare ONNX Runtime](docs/entorno/instalar-onnx-runtime.md) (in Spanish) in `~/ort-1.31.1` and build the
libraries, which takes about five minutes:

```bash
sh scripts/prepare-voice-libraries.sh ~/voice-libraries
```

```bash
sh scripts/package-linux.sh
```

The package is left in `~/paquetes` and is installed in the same way.

- [Guide](project_data/debian/README.txt)
- [Voices: how to install them and which others can be used](docs/entorno/voices.md)
- [Shortcuts](project_data/debian/SHORTCUTS.txt)

## 📊 Measurements

Milliseconds from the key to the first sound. The value is the median: half of the times it takes less.
We made them, with our own tools, so take them as a guide.

**Against Orca, in the same virtual machine with Debian 13** (November and December 2026, with earlier
versions of BlindText):

- Change of focus: BlindText 33, Orca 89.
- Silencing the voice: BlindText 9, Orca 14.
- Saying a typed letter: BlindText 14, Orca 24.
- Arrow in a list: BlindText 20, Orca 39.
- Next heading in Firefox: BlindText 15, Orca 215. Only 12 jumps.
- Memory: BlindText 40 MB. Orca 76 MB, or 124 MB with its speech service.

**On old or small computers**, with eSpeak:

- HP with a Core 2 Duo and 3 GB: a letter 16, a row 28, a line in the terminal 16, a line in
  Chromium 15, a new window 111 and a line in VS Code 85. VS Code left some lines silent there, which were corrected
  later.
- Lenovo with an AMD E-450 and Linux Mint: the reader takes 12 % of one core and 54 MB. With Mateo, 21 %
  and 70 MB.

**With integrated graphics cards**, for the neural voice Daniela:

- Intel Iris Xe: she starts to speak in 38 ms, against 100 on the processor.
- AMD Radeon HD 6320: not useful. It would need some 36 seconds for each second of voice.

The details, methods and limits are in [the measurements](docs/mediciones/README.md).

## 🤝 Who we learned from

- **[Orca](https://gitlab.gnome.org/GNOME/orca)**: it taught us what a reader has to say in Linux. Its code
  was read, not copied.
- **[NVDA](https://www.nvaccess.org/)**: the scheme of the shortcuts.
- **VoiceOver**: pausing and going on with the same key.
- **[Odilia](https://github.com/odilia-app/odilia)**: another reader for Linux in Rust, worth a look.

And it speaks thanks to **eSpeak NG**, **RHVoice**, **Piper** and **ONNX Runtime**. Without those projects it
would have no voice.

What we wanted to add:

- One single program, without a separate speech service, made to answer quickly.
- Its own copy of what is on the screen, so that it does not ask the program everything at each key.
- Letters are said in order even if the browser gets stuck.
- The menu of Cinnamon also speaks on the programs that you already visited.

## 🛠️ To develop

27 crates of Rust, without an asynchronous runtime. The whole gate runs on Linux:

```bash
bash scripts/verify_project.sh
```

See [how to contribute](CONTRIBUTING.md) and the [checks with real programs](scripts/acceptance/README.md).
There is also [how we treat each other](CODE_OF_CONDUCT.md) and [how to report a security problem](SECURITY.md) in
private.
Many documents are still in Spanish. Any help is welcome: code, translations and, above all, telling how
it works for you.

## 📄 License

BlindText is [GPL 3 or later](LICENSE). What makes it speak has its own license:

- **eSpeak NG**: GPL 3 or later.
- **RHVoice**: LGPL 2.1 or later, with a part under GPL 2 or later. **Mateo**, by Mateo Cedillo: Unlicense.
- **Piper**: GPL 3 or later. **Daniela**, trained by larcanio: her base voice has research terms, so BlindText does not
  include her.
- **ONNX Runtime**: MIT.

[What each voice asks for](docs/entorno/voices.md#licences).
