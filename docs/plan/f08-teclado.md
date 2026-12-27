# f08: teclado

objetivo: oír todas las teclas y capturar las del lector en wayland, con respaldo donde no exista el monitor.

crates: `infraestructura_wayland`, `infraestructura_entrada`, `ffi_linux`, `captura_teclado`.

depende de: f02, f05.

terminado cuando: insert más una tecla ejecuta un comando en gnome, kde y niri, y el respaldo funciona en sway. nada de esto deja teclas pegadas ni la sesión sin teclado.

cantidad de puntos: 52.

## puntos

- f08.001: reclamar `org.gnome.Orca.KeyboardMonitor` en el bus de sesión, según la decisión d07.
- f08.002: detectar si orca está corriendo y avisar con voz en vez de pelear por el nombre.
- f08.003: comprobar la existencia de `org.freedesktop.a11y.Manager`.
- f08.004: llamar a `WatchKeyboard`.
- f08.005: decodificar `KeyEvent` en el hilo de entrada.
- f08.006: implementar `SetKeyGrabs` con modificadores propios y atajos.
- f08.007: registrar cada atajo con y sin bloqueo numérico y de mayúsculas, como libatspi.
- f08.008: agrupar cambios de atajos en una ventana de 10 milisegundos.
- f08.009: llevar los modificadores virtuales del lado del lector.
- f08.010: corregir el mapeo de bloqueo numérico en la máscara de estado.
- f08.011: implementar `GrabKeyboard` y `UngrabKeyboard` para modo aprendizaje y paso directo.
- f08.012: implementar el modificador insert para distribución de escritorio.
- f08.013: implementar el modificador bloqueo de mayúsculas para distribución de portátil.
- f08.014: respetar el doble toque del modificador, que deja pasar la tecla normal.
- f08.015: probar el comportamiento del doble toque en mutter y kwin, porque está escrito distinto.
- f08.016: permitir modificadores adicionales, como insert del teclado numérico.
- f08.017: definir la tabla de atajos por modo.
- f08.018: cambiar la tabla de atajos al entrar o salir de un modo, sin perder teclas.
- f08.019: definir la tecla de corte: control solo y cualquier tecla, según preferencia.
- f08.020: subir la generación de voz en el mismo hilo de entrada, antes de cualquier otra cosa.
- f08.021: implementar repetición de teclas en modo captura.
- f08.022: implementar el modo aprendizaje: cada tecla dice qué hace.
- f08.023: implementar el modo paso directo: la próxima tecla va a la aplicación.
- f08.024: implementar el modo dormido por aplicación.
- f08.025: soltar todas las capturas ante una falla, para no dejar el teclado inutilizable.
- f08.026: probar que al matar el proceso el compositor libera las capturas al cerrarse la conexión.
- f08.027: detectar compositores sin monitor al arrancar.
- f08.028: crear `captura_teclado` como binario aparte.
- f08.029: abrir `/dev/input/event*` con el mínimo permiso.
- f08.030: detectar cuáles son teclados con `EVIOCGBIT`.
- f08.031: elegir `CLOCK_MONOTONIC` con `EVIOCSCLOCKID`.
- f08.032: capturar con `EVIOCGRAB`.
- f08.033: crear el teclado virtual con `UI_DEV_SETUP` y `UI_DEV_CREATE`.
- f08.034: reinyectar las teclas que no son del lector.
- f08.035: traducir keycode a keysym con la distribución activa de xkb.
- f08.036: seguir cambios de distribución de teclado.
- f08.037: detectar teclados nuevos y desconectados.
- f08.038: comunicar `captura_teclado` con el lector por socket unix con un formato binario fijo.
- f08.039: escribir una regla de udev opcional para los permisos.
- f08.040: salir limpio liberando `EVIOCGRAB` ante cualquier señal.
- f08.041: medir la latencia que agrega la reinyección a todo lo que se escribe.
- f08.042: evaluar `org.freedesktop.portal.InputCapture` como alternativa sin permisos.
- f08.043: evaluar libei para inyectar teclas.
- f08.044: implementar lectura pasiva de `evdev` solo para corte rápido, apagada por defecto.
- f08.045: medir la ganancia de esa lectura pasiva contra el monitor de teclado.
- f08.046: verificar en cosmic, sway y hyprland qué vía funciona, y documentarlo en la referencia 05.
- f08.047: probar con `key_event_test.py` de orca como comparación.
- f08.048: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f08.049: Marcar cada tecla con la hora del evento de origen cuando exista y con la de llegada al `hilo_entrada`, y medir de la tecla a la generación subida en percentil 99, contra el objetivo de corte de [latencia.md](latencia.md).
- f08.050: Probar que el corte no depende del `hilo_nucleo`: con el núcleo detenido a propósito, la voz igual se corta en un ciclo de audio.
- f08.051: Decidir con medición si la lectura pasiva de `evdev` (f08.044 y f08.045) pasa a recomendada: comparar de la tecla al corte por el monitor de teclado y por lectura pasiva, en gnome y en kde.
- f08.052: Decidir con medición entre eco de tecla inmediato y eco confirmado por `text-changed`: en un campo editable, tener listo el audio del carácter al recibir la tecla. Dejarlo como preferencia. Nunca en campos de contraseña.
