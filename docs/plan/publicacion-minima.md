# publicación mínima: puntos imprescindibles para el uso diario

Generado el 2026-12-06 y actualizado el 2026-12-13 a partir de los archivos de fase y de las fuentes de acreditación (`recuento-detalle.md`, `estado.md`, `recuento.md`). Un punto figura como hecho si aparece en esas fuentes; los parciales de `parciales.md` figuran aparte. Es una aproximación: el recuento oficial manda y algunos puntos acreditados solo constan en informes de `docs/reanudacion/`.

Actualización del 2026-12-11: se descontaron 14 puntos que la rama `codex` acreditó el 2026-12-06 y entraron a `main` con su integración: f18.002, f18.006, f18.046, f18.049, f19.033, f20.014, f25.003, f25.004, f25.005, f25.007, f25.008, f25.009, f25.010 y f25.012. Los nombres de los guiones son los de 1.03.09: `scripts/verificar.sh` es `scripts/verify_project.sh` y `scripts/integrar.sh` es `scripts/integrate.sh`.

criterio: lo que hace falta para usar blindtext todo el día en GNOME con Firefox o Chromium, terminales y VS Code, e instalarlo con un paquete. Quedan fuera f07, f14, f27 a f34, f36, f37 y f40, salvo lo que otra fase necesite para cerrarse.

Se retiró `f19.002` de los pendientes. El recuento oficial ya lo
acreditaba el 2026-12-05, junto con los otros puntos de navegación
del cursor. Pruebas.

`f05.032` también constaba acreditado desde el 2026-12-02.
Recuento.

Update on 2026-12-14. The dated baseline archive credits `f01.019`.
The GTK3 Tab series reached 1,024 valid samples and records p50, p95
and p99. The remaining scenarios keep `f01.004` partial.
[Measurement archive](../mediciones/2026-12-14-reference-baseline/corpus.md).

Update on 2026-12-14 (evening). Each external focus run records CPU,
memory and versions for both reader stacks, which credits `f01.018`.
[Measurements](../mediciones/2026-12-14-reference-baseline/README.md#reader-cpu-and-memory).

Update on 2026-12-14 (night). Real GTK4, Firefox and Chromium
messages are decoder test cases, which credits `f02.030`.
Recordings.

Update on 2026-12-14 (late night). Discarding an inactive application's
event costs about 150 ns, which credits `f02.033`.
[Measurement](../mediciones/2026-12-14-discard-cost/README.md).

Update on 2026-12-14 (late night). The real bus tests also run against
a private dbus-broker, which credits `f02.031`.
Notes.

Update on 2026-12-14 (late night). Qt, Firefox, Chromium and GNOME Shell match the generated AT-SPI signatures; GTK4 omits the scroll results but answers NotSupported. This credits `f03.022`.
Evidence.

Update on 2026-12-14 (late night). The interface generator phase closed after review, cleanup and the full gate. This credits `f03.023`.
Evidence.

Update on 2026-12-14 (late night). The web documents phase closed after review, cleanup and the full gate. This credits `f21.045`.
Evidence.

Update on 2026-12-14 (late night). GTK4 and Qt send no event properties, which credits `f04.017`.
Evidence.

Update on 2026-12-14 (late night). The bus loop reads the socket until `EAGAIN`, which credits `f02.039`.
[Measurement](../mediciones/2026-12-14-socket-drain/README.md).

Update on 2026-12-14 (late night). The focus batch deadline adapts to each application, which credits `f06.034`.
[Measurement](../mediciones/2026-12-14-batch-deadline/README.md).

Update on 2026-12-14 (late night). A blocked `recv` thread does not beat the `epoll` loop clearly, which credits `f02.035`.
[Measurement](../mediciones/2026-12-14-recv-thread/README.md).

Update on 2026-12-14 (late night). Busy waiting before `epoll` was measured and not adopted, which credits `f02.041`.
[Measurement](../mediciones/2026-12-14-spin-before-sleep/README.md).

Update on 2026-12-14 (late night). The decoder matches `zbus` on recorded, built and random messages, which credits `f02.029`.
Evidence.

Update on 2026-12-14 (late night). The own client beats `zbus` on round trips and gate d03 keeps it, which credits `f02.032` and `f02.036`.
[Measurement](../mediciones/2026-12-14-zbus-round-trips/README.md).

## modelo y orden de trabajo

Cada punto pendiente lleva [opus] o [sonnet]. Tandas en orden; al terminar una se cambia de modelo.

1. sonnet, 2 puntos: paquete de debian e instalador, y probar en la notebook hp.
2. opus, 13 puntos: bases: eventos, teclado, adaptador de toolkits y servicio de control.
3. sonnet, 98 puntos: pruebas de aplicaciones y portado de reglas (f04, f08, f22, f23, f24, f26), máquina con escritorios, f35.007, f35.009, f35.024 y f09.024.
4. opus, 27 puntos: audio, inicio de sesión y seguridad.
5. sonnet, 114 puntos: mediciones, manual, resto de paquetes y cierres de fase.

## resumen

- f00, entorno y proyecto: 38 puntos, 36 hechos, 2 pendientes.
- f01, línea base de medición: 37 puntos, 37 hechos, 0 pendientes.
- f02, cable d-bus propio: 41 puntos, 39 hechos, 2 pendientes.
- f03, generador de interfaces: 23 puntos, 23 hechos, 0 pendientes.
- f04, conexión a at-spi: 31 puntos, 31 hechos, 0 pendientes.
- f05, dominio y mensajes: 33 puntos, 33 hechos, 0 pendientes.
- f06, espejo local del árbol: 37 puntos, 37 hechos, 0 pendientes.
- f08, teclado: 52 puntos, 52 hechos, 0 pendientes.
- f09, audio: 41 puntos, 41 hechos, 0 pendientes.
- f10, espeak-ng en proceso: 24 puntos, 24 hechos, 0 pendientes.
- f11, primer lector usable: 34 puntos, 30 hechos, 4 pendientes.
- f12, voz neuronal: 44 puntos, 44 hechos, 0 pendientes.
- f13, aceleración por hardware: 37 puntos, 29 hechos, 8 pendientes.
- f15, texto en español: 24 puntos, 24 hechos, 0 pendientes.
- f16, presentación por rol: 132 puntos, 132 hechos, 0 pendientes.
- f17, estados y relaciones: 68 puntos, 68 hechos, 0 pendientes.
- f18, manejo de eventos: 60 puntos, 60 hechos, 0 pendientes.
- f19, texto y edición: 61 puntos, 61 hechos, 0 pendientes.
- f20, navegación general: 40 puntos, 40 hechos, 0 pendientes.
- f21, documentos web: 47 puntos, 47 hechos, 0 pendientes.
- f22, chromium y chrome: 22 puntos, 22 hechos, 0 pendientes.
- f23, firefox y thunderbird: 12 puntos, 12 hechos, 0 pendientes.
- f24, electron y vscode: 27 puntos, 27 hechos, 0 pendientes.
- f25, terminales: 16 puntos, 16 hechos, 0 pendientes.
- f26, gtk, qt y escritorios: 27 puntos, 27 hechos, 0 pendientes.
- f35, sesión y arranque: 27 puntos, 27 hechos, 0 pendientes.
- f38, seguridad y privacidad: 17 puntos, 17 hechos, 0 pendientes.
- f39, distribución: 16 puntos, 13 hechos, 3 pendientes.
- Total: 1068 puntos, 1049 hechos, 19 pendientes.

## f00: entorno y proyecto

2 pendientes de 38.

- f00.027 [sonnet]: verificar que voiceover en la mac no interfiere con el teclado capturado por esa máquina.
- `f00.029` credited. The HP laptop is the physical machine. [Decision 0117](../decisiones/0117-physical-audio-settings.md).
- `f00.032` credited. The same script starts a full niri or COSMIC session. Evidence.
- `f00.033` credited. The accessibility bus starts and lists applications in both sessions. Evidence.
- f00.038 [sonnet]: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## f01: línea base de medición

0 pendientes de 37.

- `f01.004` credited. Every scenario has a thousand samples or more. [Series](../mediciones/2026-12-23-thousand-samples/README.md).
- `f01.017` credited. Spiel and its Piper provider are not packaged for Debian, Fedora or Flathub. [Check](../mediciones/2026-12-24-spiel/README.md).
- `f01.022` credited. Waking the output adds about 3 ms. [Measurement](../mediciones/2026-12-22-physical-laptop/README.md).
- `f01.023` credited. Measured with the codec's internal loop. [Measurement](../mediciones/2026-12-22-physical-laptop/README.md).
- `f01.024` credited. The latency targets now come from the measurements. [Targets](../arquitectura.md).
- `f01.025` credited. The baseline phase is closed. Closure.
- `f01.033` credited. The scenarios are measured on a physical laptop. [Measurement](../mediciones/2026-12-23-physical-series/README.md).
- `f01.034` credited. Quantum, reported delay and analog device are recorded. [Measurement](../mediciones/2026-12-23-physical-series/README.md#latency-outside-the-reader-f01034).

## f02: cable d-bus propio

2 pendientes de 41.

- f02.028 [sonnet]: correr `cargo-fuzz` sobre el lector durante al menos 24 horas.
  The decoder target and recorded seeds
  exercise the native validation path. The shared traversal passes the
  standalone size check. The fuzz toolchain and 24-hour campaign remain pending.
- `f02.034` credited. `epoll` stays: `io_uring` saved no processor time. [Evidence](../mediciones/2026-12-21-io-uring/README.md).
- f02.037 [sonnet]: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## f03: generador de interfaces

0 pendientes de 23.


## f04: conexión a at-spi

0 pendientes de 31.

- `f04.010` credited. Discover late desktop children.
- `f04.011` credited. Register again after Socket.Available.
- `f04.012` credited. Remove applications after owner loss.
- `f04.015` credited. GTK3 returns the requested name, description and parent; the role uses `GetRole`. Evidence.
- `f04.021` credited. Filter inactive senders before decoding.
- `f04.022` credited. Discard superseded events.
- `f04.027` credited. Compare the complete live GTK trees with an independent AT-SPI client.
- `f04.029` credited. The phase closed after review, a registration fix and cleanup. Evidence.
- `f04.030` credited. Subscribe to visible changes during review and reserve pointer polling for diagnostics.
- `f04.031` credited. GTK, Qt, Firefox and Chromium are timed with and without the reader. Evidence.

## f05: dominio y mensajes

Sin pendientes.

## f06: espejo local del árbol

0 pendientes de 37.

- `f06.032` credited. Phase closure.
- `f06.036` credited. Lists do not prefetch, by [decision 0115](../decisiones/0115-no-sibling-prefetch.md). Measurement.

## f08: teclado

0 pendientes de 52.

- `f08.002` credited. Warn when Orca already owns the monitor.
- `f08.005` credited. Both profiles decoded native keyboard events in the input worker. Behavior and wire evidence.
- `f08.010` credited. Num Lock is always reported as Mod2, and the keypad follows it. Evidence.
- `f08.016` credited. Keypad Insert works as a reader key and never blocks typing in GNOME 48. Evidence.
- `f08.017` credited. Use separate focus and browse shortcuts.
- `f08.018` credited. Switch grabs without losing application keys.
- `f08.020` credited. Interrupt the audio and speech generations before publishing input.
- `f08.023` credited. Pass the next key to the application.
- `f08.024` credited. Toggle sleep for the focused application with the reader key and D.
- `f08.028` credited. Build and test the standalone keyboard helper.
- `f08.035` credited. The active layout gives every key its letter. Evidence.
- `f08.036` credited. Layout changes made with a key or a command are followed in Sway, Hyprland and Xfce. Evidence.
- `f08.045` credited. The passive cut gains 0.35 to 0.44 ms of median in GNOME. Evidence.
- `f08.046` credited. COSMIC and niri serve the monitor; Sway and Hyprland use the reader's own. Evidence.
- `f08.048` credited. The keyboard phase is closed. Closure.
- `f08.051` credited. The passive cut stays optional and is not recommended. Evidence.

## f09: audio

0 pendientes de 41.

- `f09.001` credited. Exercise the PipeWire stream API.
- `f09.002` credited. Document the safety invariants in ffi_pipewire.
- `f09.016` credited. The consumption of the silent output is measured. [Measurement](../mediciones/2026-12-24-awake-output/README.md).
- `f09.017` credited. The `output-awake` preference lets the output rest on battery. Evidence.
- `f09.020` credited. The reader tells each change of its output to Bluetooth. Evidence.
- `f09.022` credited. 256 frames is the only size without errors. [Measurement](../mediciones/2026-12-22-physical-laptop/README.md).
- `f09.023` credited. [Keep the PipeWire quantum negotiable](../mediciones/2026-12-19-graph-quantum/README.md).
- `f09.024` credited. [Retain PipeWire conversion after comparing spectral images at 48 kHz](../mediciones/2026-12-19-resampling/README.md).
- `f09.025` credited. PipeWire's conversion won in f09.024, so the reader needs no resampler of its own. [Measurement](../mediciones/2026-12-19-resampling/README.md).
- `f09.026` credited. Exercise memory-mapped ALSA playback.
- `f09.027` credited. Feed stereo ALSA playback at the voice rate.
- `f09.028` credited. Start ALSA playback when PipeWire is unavailable.
- `f09.029` credited. Both profiles run the core and voice at nice level -11 in the real GNOME service. Evidence.
- `f09.030` credited. A sandboxed reader raises its threads through the portal. Evidence.
- `f09.031` credited. Verify short CPU slices on the core, input and live bus workers.
- `f09.032` credited. The core and voice stay on performance cores of a simulated hybrid topology. Evidence.
- `f09.033` credited. Not adopted. [Decision 0117](../decisiones/0117-physical-audio-settings.md).
- `f09.034` credited. With the raised threads, no underrun or late callback with four busy loops on two CPUs. Evidence.
- `f09.036` credited. The audio phase is closed. Closure.

## f10: espeak-ng en proceso

0 pendientes de 24.

- `f10.001` credited. The binding covers what the reader uses, by [decision 0116](../decisiones/0116-espeak-api-scope.md).
- `f10.008` credited. The user understands up to 375 words per minute. Listening.
- `f10.017` credited. The eSpeak phase is closed. Closure.
- `f10.022` credited. The first audio does not depend on the length of the text. [Measurement](../mediciones/2026-12-22-first-pcm-length/README.md).

## f11: primer lector usable

4 pendientes de 34.

- f11.024 [sonnet]: probar con el usuario en la máquina virtual.
- f11.025 [sonnet]: anotar todo lo que el usuario pida cambiar.
- f11.026 [sonnet]: marcar el hito 1 en `docs/plan/estado.md`.
- f11.027 [sonnet]: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## f12: voz neuronal

0 pendientes de 44.

- `f12.025` credited. Kokoro runs in the reader's engine and needs about one second. [Measurement](../mediciones/2026-12-23-other-neural-voices/README.md).
- `f12.026` credited. Supertonic 3 needs 127 to 742 ms and does not stream. [Measurement](../mediciones/2026-12-23-other-neural-voices/README.md).
- `f12.027` credited. The user prefers Daniela High to Kokoro and Supertonic. Listening.
- `f12.028` credited. Cache isolated word pronunciations for Daniela.
- `f12.032` credited. The next line is prepared while the reader is quiet. [Measurement](../mediciones/2026-12-23-anticipated-lines/README.md).
- `f12.033` credited. Any real work stops the preparation. [Measurement](../mediciones/2026-12-23-anticipated-lines/README.md).
- `f12.034` credited. Hits, waste and first audio are measured. [Measurement](../mediciones/2026-12-23-anticipated-lines/README.md).
- `f12.040` credited. The eleven scenarios of f01 are measured with Daniela. [Measurement](../mediciones/2026-12-23-neural-scenarios/README.md).
- `f12.041` credited. The neural voice phase is closed. Closure.
- `f12.042` credited. A medium voice can navigate while Daniela reads. [Measurement](../mediciones/2026-12-23-navigation-voice/README.md).
- `f12.043` credited. Inference stays on performance cores; efficiency cores cannot keep up. [Measurement](../mediciones/2026-12-22-daniela-cores/README.md).
- `f12.044` credited. The heartbeat has no clear gain and is not adopted. [Measurement](../mediciones/2026-12-24-rest-and-heartbeat/README.md).

## f13: aceleración por hardware

8 pendientes de 37.

- `f13.006` credited. Define the versioned hardware profile format.
- `f13.007` credited. The packaged benchmark measured first PCM, total synthesis time, real-time factor and p99 in both warm and idle series with actual Daniela weights. Raw observations and comparison.
- `f13.008` credited. All twelve idle trials recorded at least ten seconds before synthesis. Idle observations.
- `f13.009` credited. The installer measures each device and keeps the lowest p99. [Measurement](../mediciones/2026-12-23-daniela-device/README.md).
- `f13.010` credited. A login check measures again after a change of voice, driver or machine. [Decision](../decisiones/0122-choose-daniela-device.md).
- `f13.011` credited. The `daniela-device` preference forces the device in the real reader. Evidence.
- `f13.012` credited. A missing plugin, a missing device and three injected failures end with the whole phrase on the processor. Evidence.
- `f13.013` credited. OpenVINO's processor plugin uses oneDNN and is 8 % slower here. [Measurement](../mediciones/2026-12-23-daniela-device/README.md#onednn).
- `f13.014` credited. XNNPACK does not make Daniela faster. [Measurement](../mediciones/2026-12-24-xnnpack/README.md).
- `f13.015` credited. The installer accepts only the pinned wheel next to the ONNX Runtime tested with it. Evidence.
- `f13.016` credited. The plugin receives a single `load_config` option. Evidence.
- `f13.017` credited. `load_config` asks for `LATENCY`. Evidence.
- `f13.018` credited. `load_config` asks for one stream. Evidence.
- `f13.019` credited. `load_config` sets `CACHE_DIR` with `OPTIMIZE_SPEED`. Evidence.
- `f13.020` credited. With 16 bits the Iris Xe starts a navigation phrase in 27 to 38 ms. [Measurement](../mediciones/2026-12-24-iris-xe/README.md).
- `f13.021` credited. Measured on the i5-1240P. [Measurement](../mediciones/2026-12-22-daniela-cores/README.md).
- f13.022 [sonnet]: probar la npu intel en un equipo meteor lake o más nuevo, con `linux-npu-driver`.
- `f13.023` credited. The decoder uses two fixed widths. No NPU was tested. [Measurement](../mediciones/2026-12-24-iris-xe/README.md#fixed-widths).
- `f13.024` credited. ONNX Runtime adds 25 us to each run, so its layer stays. [Measurement](../mediciones/2026-12-23-daniela-device/README.md#cost-of-onnx-runtime-around-openvino).
- f13.025 [sonnet]: probar migraphx en gpu radeon.
- f13.026 [sonnet]: probar npu amd con `amdxdna`, marcada experimental.
- f13.027 [sonnet]: documentar el estado real de la npu amd en linux tras probar.
- f13.028 [sonnet]: probar cuda en gpu nvidia.
- f13.029 [sonnet]: probar tensorrt con caché de motor.
- f13.030 [sonnet]: medir el despertar de gpu discreta en notebook.
- `f13.031` credited. WebGPU works, three times slower than OpenVINO on the same card. [Measurement](../mediciones/2026-12-24-iris-xe/README.md#webgpu-over-vulkan).
- `f13.032` credited. The reader and Daniela pass on aarch64. [Measurement](../mediciones/2026-12-24-aarch64/README.md).
- `f13.033` credited. Compiled models are reused from the cache folder of the user. Evidence.
- `f13.034` credited. Ready in 1.7 s with an empty cache and 0.8 s with a filled one. Evidence.
- `f13.035` credited. The card is as fast after ten seconds of rest. [Measurement](../mediciones/2026-12-24-iris-xe/README.md#rest).
- `f13.036` credited. The device results are published. [Measurement](../mediciones/2026-12-23-daniela-device/README.md).
- f13.037 [sonnet]: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## f15: texto en español

0 pendientes de 24.

- `f15.003` credited. Cardinal and ordinal agreement, signed values and line boundaries have unit coverage. Both VS Code reader profiles pronounced the Spanish counts and ordinal correctly. Live evidence.
- `f15.005` credited. Currency and unit grammar includes signed values, guaraníes, battery energy, data rates and percentages. Both profiles read the expected normalized editor line. Live evidence.
- `f15.016` credited. Recognize English identifier parts in the Spanish programming profile.
- `f15.022` credited. Milestone 2 records the Spanish normalization corpus
  and the two spoken editor runs. Milestone evidence.
- `f15.023` credited. The normalization review and Debian checks cover
  bounded formatting and live speech. Phase evidence.

## f16: presentación por rol

sin pendientes detectados.

## f17: estados y relaciones

Sin pendientes.

## f18: manejo de eventos

0 pendientes de 60.


## f19: texto y edición

Sin pendientes.

## f20: navegación general

0 pendientes de 40.

- `f20.037` credited. Milestone 3 with Daniela in GTK and Qt.
- `f20.038` credited. Navigation engineering review and cleanup.

## f21: documentos web

0 pendientes de 47.


## f22: chromium y chrome

0 pendientes de 22.

- `f22.001` credited. Chromium recorded Orca detection with the
  compatibility flag in both modifier profiles.
  Browser evidence
- `f22.002` and `f22.003` credited. Chromium displayed native and web
  accessibility in both configurations and the screen reader flag in
  Orca compatibility mode with both modifiers.
  Chromium WebUI evidence
- `f22.004` credited. Debian 13 exposes Chromium before reader startup.
  Evidence
  Browser-first registration evidence
- `f22.005` credited. Offer a restart when accessibility starts after the browser.
  Evidence
- `f22.006` credited. Verify forced renderer accessibility in Debian Chromium and Google Chrome Stable.
  Evidence
- `f22.008` credited. The document subtree matched the internal AX fixture.
  Evidence
  Tree comparison evidence
- `f22.011` credited. Caret movement and inline completion passed.
  Evidence
- `f22.012` credited. Chromium announced the inserted button and restored focus after removal.
  Evidence
- `f22.013` credited. Chromium distinguished identically named controls in both directions.
  Evidence
- `f22.014` credited. Chromium announced tab and menu selections without moving focus.
  Evidence
- `f22.015` credited. Selection collapse no longer repeats the letter.
  Evidence
- `f22.016` credited. Chromium announced both window activations with their focused controls.
  Evidence
- `f22.017` credited. Chromium spoke the address bar, tabs, menu items and bookmark dialog.
  Evidence
- `f22.018` credited. [Down in Chromium with both readers and modifiers](../mediciones/2026-12-17-chromium-arrows/README.md).
- `f22.019` credited. Chromium read both PDF paragraphs in order.
- `f22.020` credited. Close the Chromium phase after default browser checks and review.
  Evidence
- `f22.021` credited. Chromium review combines repeated updates and reads both final lines.
- `f22.022` credited. [The Chromium plain text comparison recorded a BlindText reading timeout](../mediciones/2026-12-18-chromium-text/README.md).

## f23: firefox y thunderbird

0 pendientes de 12.

- `f23.001` credited. Firefox spoke the first Tab after live activation.
- `f23.002` credited. Firefox distinguished a typed letter from a live update.
- `f23.003` credited. Firefox skipped transient focus before both page buttons.
- `f23.004` credited. Firefox announced its native context menu before the first item.
- `f23.005` credited. Firefox joined inline links to their text at three scales.
- `f23.008` credited. Thunderbird read the list, message body and plain text reply.
- `f23.009` credited. Thunderbird reply selection, spelling and focus recovery.
- `f23.010` credited. [Firefox and Thunderbird comparison with Orca](../mediciones/2026-12-18-thunderbird/README.md).
- `f23.011` credited. Milestone 4 is closed. Both browsers read and jump across a page of 9,994 paragraphs. Evidence.
- `f23.012` credited. The phase closed after review, a focus fix and cleanup. Closure.

## f24: electron y vscode

0 pendientes de 27.

- `f24.004` credited. Detect Electron applications by their root name.
- `f24.005` credited. Distinguish the VS Code editor from Find.
- `f24.007` credited. Read the native editor input through AT-SPI Text.
- `f24.008` credited. [Measure cursor movement in 100,000 lines](../mediciones/2026-12-18-vscode/README.md).
- `f24.009` credited. Respect the indentation preference in VS Code.
- `f24.010` credited. Read line errors and warnings.
- `f24.011` credited. Announce each configured severity once on line changes.
- `f24.012` credited. Read each F8 diagnostic once.
- `f24.013` credited. Read the command output in Accessible View with both modifiers.
- `f24.014` credited. Read the Accessibility Help editor and return to the file.
- `f24.015` credited. Open a file through Quick Open and a command through the command palette.
- `f24.016` credited. Navigate both file names in the Explorer tree.
- `f24.017` credited. Both profiles navigated both global search results. Evidence.
- `f24.018` credited. Both profiles read the modified file and both sides of the Git diff. Evidence.
- `f24.019` credited. Read debugger entry and two steps.
- `f24.020` credited. Read live terminal output once before opening Accessible View.
- `f24.021` credited. Read chat focus, an unsent draft, native help and the return to the editor.
- `f24.022` credited. Navigate Markdown and code cells.
- `f24.023` credited. Both profiles verified the selectable programming preference. Evidence.
- `f24.024` credited. Both profiles read code with named punctuation and separated identifiers. Evidence.
- `f24.025` credited. Test Slack recovery, Discord setup and updater focus, and Obsidian onboarding.
- `f24.026` credited. Read Tauri window controls and WebKit buttons in Yaak with both modifiers.
- `f24.027` credited. The editor, app and terminal paths were reviewed and
  the terminal passed with both reader modifiers. Phase evidence.

## f25: terminales

0 pendientes de 16.

- `f25.014` credited. Milestone 5 records the VS Code and terminal checks
  with both reader profiles. Milestone evidence.
- `f25.015` credited. The VTE burst passed and the terminal review
  covers aggregation, cancellation and review. Phase evidence.

## f26: gtk, qt y escritorios

0 pendientes de 27.

- `f26.001` credited. `ToolkitName` selects the AT-SPI property, text
  attribute and edit rules. GTK4 and Qt passed with both reader keys.
  Adapter evidence
- `f26.002` credited. Both modifier profiles heard related GTK help,
  information bars and embedded alerts, and followed native tree focus.
  GTK evidence
- `f26.003` credited. Both profiles heard the automatic dialog title
  and followed table and mnemonic focus.
  Toolkit parity evidence
- `f26.004` credited. Both profiles read links, editor lines, selection
  and a heading in WebKitGTK.
- `f26.005` credited. Servo's window is read; Orca's script adds no rule of its own. Evidence.
- `f26.006` credited. Insert and Caps Lock read the Quick Settings
  volume slider and the Run dialog error once per submission.
  GNOME Shell evidence
- `f26.007` credited. KWin exposes the selected window's name on a
  focused list item. The reader announces it before Alt is released.
  KWin evidence
- `f26.008` credited. Both modifiers announced the Xfwm selection before Alt release.
  Switcher wire evidence
- `f26.009` credited. The standalone daemon announced its title and
  body and saved them in history with both reader modifiers.
  Notification evidence
- `f26.010` credited. GNOME Shell and KWin announced each application
  or window during Alt+Tab with both reader modifiers.
  Switcher evidence
- `f26.011` and `f26.012` credited. Both modifier profiles read
  GNOME Shell's overview and calendar panel and GNOME Settings'
  Accessibility panel.
  GNOME evidence
- `f26.013` credited. Nautilus and Dolphin announced both fixture
  files and the reader shortcut completed with Insert and Caps Lock.
  File manager evidence
- `f26.014` credited. GNOME Text Editor and Kate read the fixture
  lines with both modifiers.
  Editor evidence
- `f26.015` credited. Both modifier profiles read controls in the
  XDG portal's Open File and Save File dialogs and followed the
  focus back to the application after Escape.
  Portal evidence
- `f26.016` credited. GNOME's lock screen announced the editable password
  field with both reader profiles. Seat evidence.
- `f26.017` credited. The interface of niri is read, with its workspace announcements. Evidence.
- `f26.018` credited. Keyboard and GTK pass in COSMIC; its own applications publish nothing. Evidence.
- `f26.019` credited. Both session managers passed the window switch check.
  Evidence
- `f26.020` credited. Both profiles read the title, result and controls.
  Evidence
- `f26.021` credited. Both profiles read the confined Calculator snap. Evidence.
- `f26.022` credited. Both profiles followed Swing focus and checkbox changes.
  Evidence
- `f26.023` credited. Debian's GTK has no AccessKit, and that value turns accessibility off. Check.
- `f26.024` credited. The toolkit and desktop table links each observed
  difference to the Debian fixture and describes the remaining gaps.
  [Toolkit behavior](../entorno/toolkit-behavior.md)
- `f26.025` credited. The own keyboard also serves X11, without `DeviceEventController`. [Decision](../decisiones/0120-own-keyboard-monitor.md).
- `f26.026` credited. Both profiles passed in Xfce. Evidence.
- `f26.027` credited. The toolkits and desktops phase is closed. Closure.

## f35: sesión y arranque

Sin pendientes.

The Debian graphical seats verified the GNOME and Plasma switches, GDM speech, audio
handoff and GNOME lock.

- `f35.001` to `f35.004` credited with the Debian user service lifecycle.
  Service evidence
- `f35.005` and `f35.006` credited with GNOME's conditional autostart entry
  and Super+Alt+S in both reader profiles.
  Autostart evidence
- `f35.008` credited with a real Orca handoff, the spoken warning and
  recovery of both modifiers. Handoff evidence
- `f35.016` credited with the private service failure journal in both profiles.
  Journal evidence
- `f35.020` credited with twelve service startups measured at the reference
  allocation, from systemd process creation to the first speech segment.
  Startup measurement
- `f35.021` credited with an explicit process and keyboard handoff in both profiles.
  Replacement evidence
- `f35.022` to `f35.024` credited with the real reader control service,
  spoken messages, same-PID preferences reload, clean quit and modular
  introspection in both modifier profiles.
  Control evidence
- `f35.026` credited with the instrumented 500 ms startup gate.
  Startup evidence
- `f35.027` credited after the restarted service announced the
  confirmed focus first in both modifier profiles. The two release
  runs reached speech within 191 ms of SIGKILL.
  [Restart evidence](../mediciones/2026-12-16-session-restart/README.md)

- `f35.007` credited. Plasma's switch starts and stops the reader with both modifiers. Evidence.
- `f35.009` credited. Debian GDM account synthesized both Spanish and English with the system eSpeak library and voice data. Evidence.
- `f35.010` credited. GDM directly launches BlindText in its private session
  bus. Both profiles announced the login controls over its audio stream.
  The optional Debian installation restored the original Orca entry.
  Evidence.
- `f35.011` credited. Both profiles heard the password, session and login
  controls of the shipped SDDM form and signed in. Evidence.
- `f35.012` credited. Both profiles heard gtkgreet inside cage from the
  real greetd service and signed in. Evidence.
- `f35.013` credited. Both modifier profiles used the GDM audio graph,
  authenticated, stopped the greeter reader and spoke through the active
  user audio graph. Handoff evidence.
- `f35.014` credited. The same sole reader handled GNOME unlock in both
  profiles and accepted speech afterward. Seat evidence.
- `f35.017` credited. Both profiles kept the reader and resumed speech after
  an ACPI S3 cycle in the Debian guest. Suspend evidence.
- `f35.018` credited. Real GDM login switched to the second Debian account
  and returned to the original reader with both modifiers.
  Switch evidence.
- `f35.019` credited. Both reader modifiers announced the native GNOME
  shutdown and restart confirmations. The guest powered off with Insert
  and restarted with Caps Lock.
  Evidence.
- `f35.025` credited. Phase closure.

The session handoff
records the Linux seats and lifecycle checks still required by these points.

## f38: seguridad y privacidad

0 pendientes de 17.

- `f38.001` credited. Audit password speech and storage.
- `f38.002` credited. Suppress password echo in Firefox and Chromium.
- `f38.003` credited. Keep keys and text out of default reader logs.
- `f38.004` credited. Announce diagnostic phrase recording in the session language.
- `f38.005` credited. Restrict the reader service to Unix sockets.
- `f38.006` credited. Harden the user service and check its live process flags.
- `f38.007` credited. Restrict the keyboard helper.
- `f38.008` credited. Validate incoming D-Bus messages before dispatch.
- `f38.009` credited. Fuzz voice and preference decoders.
- `f38.010` credited. Verify pinned downloads for Daniela and Mateo.
- `f38.011` credited. Check both lockfiles with cargo audit and cargo deny.
- `f38.012` credited. Review every unsafe block and initialize PipeWire samples before borrowing.
- `f38.013` credited. Run concurrency tests under Miri.
- `f38.014` credited. Run native sanitizers on concurrency and non-braille FFI crates.
- `f38.015` credited. Review control service callers.
- `f38.016` credited. [Document the desktop threat model](../threat-model.md).
- `f38.017` credited. Close the security phase after review, verification and cleanup.

## f39: distribución

Debian packaging verified the accessible installer, both manuals, the shortcut list, Orca migration instructions, and build cleanup. Evidence

3 pendientes de 16.

- `f39.001` credited with release archives built and checked on
  Debian 13 and Ubuntu 26.04. Debian passed both graphical reader
  profiles and the full gate.
  Distribution evidence
- `f39.002` and `f39.003` credited with Fedora 45 and Arch archives.
  Both userspaces built and ran both executables and verified the
  installer. The shared installer passed the Ubuntu regression, both
  Debian reader profiles and the full gate.
  Distribution evidence
- `f39.005` credited after the Daniela integrity check, the fresh Mateo
  download and native synthesis, both reader profiles and the full Debian gate.
  Voice evidence
- `f39.006` credited. The installer chooses the device and the voice by measuring. [Evidence](../mediciones/2026-12-23-daniela-device/README.md).
- `f39.011` credited with the default and named Orca GSettings profiles.
  Debian verified the imported settings and both reader modifiers.
  Import evidence
- `f39.012` credited. A Debian 13 live ISO built with the portable reader,
  booted into GNOME, started BlindText automatically, produced PCM on its
  virtual sound card, recovered with Orca on a forced failure and powered down.
  Evidence.
- f39.013 [sonnet]: publicar licencias de voces.
  The Daniela package notice now matches the documented provenance.
  The pinned publisher README declares MIT in repository metadata.
  Confirmation of its scope for the fine-tuned weights remains pending.
- f39.014 [sonnet]: crear un canal de reportes accesible.
  The [text-only issue template](../../.github/ISSUE_TEMPLATE/bug-report.md)
  is ready. Public tracker access and keyboard or screen reader verification
  remain pending.
- f39.016 [sonnet]: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
