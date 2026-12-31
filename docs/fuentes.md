# fuentes consultadas

todo se leyó el 2026-11-01. donde dice commit, el código se bajó en esa versión exacta.

## leídas en su código fuente

- [at-spi2-core](https://gitlab.gnome.org/GNOME/at-spi2-core), versión 2.62.0, commit `98a7248` del 2026-10-23: `xml/`, `atspi/`, `atk-adaptor/`, `registryd/`, `bus/`, `devel-docs/`.
- [orca](https://gitlab.gnome.org/GNOME/orca), versión 51.2, commit `c91ce17` del 2026-10-30: `src/orca/`, `docs/`, `help_ng/`, `orca.service`.
- [mutter](https://gitlab.gnome.org/GNOME/mutter), rama main: `data/dbus-interfaces/org.freedesktop.a11y.xml`, `src/backends/meta-a11y-manager.c`, `data/dbus-interfaces/org.freedesktop.RealtimeKit1.xml`.
- [kwin](https://github.com/KDE/kwin), rama master: `src/a11ymanager.cpp`, `src/org.freedesktop.a11y.xml`.
- [gtk](https://gitlab.gnome.org/GNOME/gtk), rama main: `gtk/a11y/`, `gtk/gtkatcontext.c`.
- [qtbase](https://github.com/qt/qtbase), rama dev: `src/gui/accessible/linux/`.
- [chromium](https://github.com/chromium/chromium), rama main: `docs/accessibility/`, `ui/accessibility/`, `content/browser/accessibility/`.
- [firefox](https://github.com/mozilla-firefox/firefox), rama main: `accessible/docs/`, `accessible/atk/`.
- [electron](https://github.com/electron/electron), rama main, versión publicada 45.2.1: `docs/`, `shell/browser/api/electron_api_app.cc`.
- [vscode](https://github.com/microsoft/vscode), rama main, y [vscode-docs](https://github.com/microsoft/vscode-docs).
- [linux](https://github.com/torvalds/linux), rama master: `Documentation/`, `drivers/accessibility/`, `include/uapi/linux/`, `drivers/tty/vt/vc_screen.c`.
- [pipewire](https://gitlab.freedesktop.org/pipewire/pipewire), rama master: `src/pipewire/stream.h`, `src/pipewire/keys.h`, `doc/dox/`.
- [xdg-desktop-portal](https://github.com/flatpak/xdg-desktop-portal), rama main: `data/`.
- [piper1-gpl](https://github.com/OHF-Voice/piper1-gpl), versión 1.8.0: `libpiper/`, `docs/`.
- [espeak-ng](https://github.com/espeak-ng/espeak-ng): `src/include/espeak-ng/`.
- [speech dispatcher](https://github.com/brailcom/speechd): `doc/ssip.texi`.
- [libspeechprovider](https://github.com/project-spiel/libspeechprovider): `interface/org.freedesktop.Speech.Provider.xml`.
- [brltty](https://github.com/brltty/brltty): `Programs/brlapi.h.in`.
- [liblouis](https://github.com/liblouis/liblouis), versión 3.39.0: `liblouis/liblouis.h.in`.
- [atspi para rust](https://github.com/odilia-app/atspi), versión 0.31.0.
- [odilia](https://github.com/odilia-app/odilia).
- [accesskit](https://github.com/AccessKit/accesskit).
- [protocolo de herramientas de chrome](https://github.com/ChromeDevTools/devtools-protocol): `json/browser_protocol.json`.
- [core-aam de w3c](https://github.com/w3c/aria): `core-aam/index.html`.

## leídas en documentación publicada

- [especificación de d-bus](https://dbus.freedesktop.org/doc/dbus-specification.html), versión 0.43, revisión del 2024-10-29.
- [proveedores de ejecución de onnx runtime](https://onnxruntime.ai/docs/execution-providers/).
- [proveedor openvino](https://onnxruntime.ai/docs/execution-providers/OpenVINO-ExecutionProvider.html).
- [proveedor vitis ai](https://onnxruntime.ai/docs/execution-providers/Vitis-AI-ExecutionProvider.html).
- [notas de openvino 2026](https://docs.openvino.ai/2026/about-openvino/release-notes-openvino.html).
- [voces de piper](https://huggingface.co/rhasspy/piper-voices).
- [voces de kokoro](https://huggingface.co/hexgrad/Kokoro-82M).
- [kokoro para transmisión](https://huggingface.co/msgflux/Kokoro-82M-streaming-onnx).
- [supertonic](https://github.com/supertone-inc/supertonic), archivado.
- [accesibilidad en niri](https://niri-wm.github.io/niri/Accessibility.html).
- [lanzamiento de niri 25.08](https://lwn.net/Articles/1036625).

## versiones consultadas en los repositorios oficiales

- [Rust 1.101.0](https://github.com/rust-lang/rust/releases/tag/1.101.0), confirmado en los toolchains de la Mac y Debian el 2026-12-31.
- [onnx runtime](https://github.com/microsoft/onnxruntime/releases): 1.31.1.
- [openvino](https://github.com/openvinotoolkit/openvino/releases): 2026.4.1.
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx/releases): 2.0.1.
- [ort](https://github.com/pykeio/ort/releases): 2.0.0-rc.15.
- [linux-npu-driver](https://github.com/intel/linux-npu-driver/releases): 1.38.0.
- [amdmigraphx](https://github.com/ROCm/AMDMIGraphX/releases): `rocm-10.1`.
- [tensorrt](https://github.com/NVIDIA/TensorRT/releases): 11.4.
- [mathcat](https://github.com/daisy/MathCAT/releases): 0.7.7.

## fuentes secundarias

se usaron solo para orientar, y lo que dicen está marcado como dudoso donde corresponde.

- [modernizar la accesibilidad, lwn](https://lwn.net/Articles/971541/).
- [informe stf de gnome](https://blogs.gnome.org/tbernard/2025/04/11/gnome-stf-2024/).
- [actualización de newton, osnews](https://www.osnews.com/story/139996/update-on-newton-the-wayland-native-accessibility-project/).
- [orca con newton en codeberg](https://codeberg.org/WaylandNewton/orca).
- [cosmic alpha 3](https://blog.system76.com/post/cosmic-alpha-3).
- [paquete migraphx en pypi](https://pypi.org/project/onnxruntime-migraphx/).
- [ryzen ai en arch](https://github.com/craigchandler/ryzen-ai-arch).
- [npu amd en zimaos](https://www.zimaspace.com/docs/hardware/amd-ryzen-ai-npu-on-zimaos).
- [comparación de voces de picovoice](https://picovoice.ai/blog/on-device-tts/).

## lo que no pude confirmar

- el estado actual de cosmic, sway y hyprland con el monitor de teclado.
- si newton cerró su protocolo en 2026.
- el soporte real de npu amd en linux.
- números de latencia de voces neuronales en hardware real: no existe una comparación confiable, y por eso el plan mide todo.
- el comportamiento real de las propiedades dentro del evento: se leyó en el código, falta probarlo.
