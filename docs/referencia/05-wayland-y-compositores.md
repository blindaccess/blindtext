# referencia 05: wayland y compositores

fuentes leídas: `data/dbus-interfaces/org.freedesktop.a11y.xml` y `src/backends/meta-a11y-manager.c` de mutter rama main; `src/a11ymanager.cpp` de kwin rama master; `atspi/atspi-device-a11y-manager.c` de at-spi2-core 2.62.0; documentación de niri y `devel-docs/new-protocol.rst`. fecha de lectura: 2026-11-01.

## el problema de fondo

en x11 cualquier programa podía escuchar el teclado de todo el sistema. en wayland no: cada aplicación recibe solo sus teclas. la nota `devel-docs/de-controller.rst` lo dice directo: el controlador de dispositivos funciona en x11 pero no en wayland, porque no hay ganchos para espiar teclado ni mouse. `devel-docs/at-spi3.rst` agrega que `ATSPI_COORD_TYPE_SCREEN` no se puede cumplir en wayland.

un lector necesita tres cosas que wayland no da por defecto: oír todas las teclas, capturar sus atajos sin que lleguen a la aplicación, y saber qué hay debajo del mouse. la solución actual son dos interfaces d-bus que implementa el compositor.

## nombre y ruta

- nombre en el bus de sesión: `org.freedesktop.a11y.Manager`.
- ruta: `/org/freedesktop/a11y/Manager`.
- interfaces: `org.freedesktop.a11y.KeyboardMonitor` y `org.freedesktop.a11y.PointerLocator`.

## `org.freedesktop.a11y.KeyboardMonitor`

- método `GrabKeyboard`, entra nada, sale nada: captura todas las teclas. llegan por `KeyEvent` y el compositor no las procesa, incluidos los bloqueos de mayúsculas, números y desplazamiento. dura hasta `UngrabKeyboard` o hasta cerrar la conexión d-bus.
- método `UngrabKeyboard`, entra nada, sale nada: revierte `GrabKeyboard`. los atajos de `SetKeyGrabs` siguen vigentes.
- método `WatchKeyboard`, entra nada, sale nada: mira todas las teclas sin quitárselas a nadie. llegan por `KeyEvent` y el compositor las procesa igual.
- método `UnwatchKeyboard`, entra nada, sale nada: revierte `WatchKeyboard`.
- método `SetKeyGrabs`, entra modifiers: `au`, keystrokes: `a(uu)`, sale nada: reemplaza los atajos capturados por este cliente.
- señal `KeyEvent`, lleva released: `b`, state: `u`, keysym: `u`, unichar: `u`, keycode: `q`.

detalle de `SetKeyGrabs`:

- `modifiers` son keysym de xkb que actúan como modificador propio, por ejemplo insert o bloqueo de mayúsculas. esas teclas se capturan, y todo lo que se pulse mientras están abajo también.
- `keystrokes` son pares de keysym más máscara de modificadores xkb.
- si un modificador propio se pulsa solo, el compositor ignora el par de pulsar y soltar, salvo que llegue una segunda pulsación dentro de un tiempo razonable como el retardo de repetición. en ese caso la segunda se procesa normal. así insert doble sigue funcionando como insert.

detalle de `KeyEvent`:

- `released` es verdadero al soltar.
- `state` es la máscara xkb de modificadores.
- `keysym` es el símbolo xkb.
- `unichar` es el carácter unicode, o cero.
- `keycode` depende del hardware. en kwin vale el código del kernel más 8.

## `org.freedesktop.a11y.PointerLocator`

- método `QueryPointer`, entra nada, sale app_data: `a{sv}`, rel_x: `d`, rel_y: `d`: devuelve qué ventana está debajo del puntero y la posición relativa a su superficie.
- señal `PointerPositionChanged`, lleva nada: avisa que el puntero se movió después del último `QueryPointer`.

claves de `app_data`:

- `app-dbus-name`, tipo `s`: nombre de la aplicación en el bus de accesibilidad.
- `toplevel-object-path`, tipo `o`: ruta de la ventana.
- `pid`, tipo `i`: proceso.

el error `org.freedesktop.a11y.UnknownToplevel` significa que el cliente debajo del puntero no se puede examinar.

el mecanismo se diseñó como acelerador natural: `QueryPointer` agenda una sola señal. después de la señal, el lector vuelve a llamar. así la frecuencia no depende del mouse. en libatspi este flujo existe desde 2.59.90 como señal `pointer-moved`.

## quién puede usar estas interfaces: dato crítico

ni mutter ni kwin dejan entrar a cualquiera. los dos tienen el nombre `org.gnome.Orca.KeyboardMonitor` escrito en el código:

- mutter, `meta-a11y-manager.c`: llama a `meta_dbus_access_checker_allow_sender` con `org.gnome.Orca.KeyboardMonitor`. todo lo demás recibe `Access denied`, tanto en teclado como en puntero.
- kwin, `a11ymanager.cpp`, función `checkPermission`: pregunta el dueño de `org.gnome.Orca.KeyboardMonitor` y lo compara con el que llama. si no coincide responde `Only screen readers are allowed to use this interface`. en kwin el chequeo protege el teclado; `QueryPointer` no lo llama.
- libatspi arma el nombre como `<app_id>.KeyboardMonitor`, y orca pasa `org.gnome.Orca` en `Atspi.Device.new_full`.
- mutter tiene una salida para pruebas: `meta_debug_control_is_a11y_manager_without_access_control` apaga el chequeo.

qué significa para blindtext:

- un lector nuevo no puede usar estas interfaces con un nombre propio en gnome ni en kde.
- el bus de sesión deja reclamar cualquier nombre libre, así que blindtext puede tomar `org.gnome.Orca.KeyboardMonitor` si orca no está corriendo. esto funciona hoy, pero depende de un nombre ajeno. es una medida de transición.
- la solución correcta es proponer upstream un mecanismo general. queda como tarea en el plan.
- el respaldo sin depender de nadie es evdev con uinput, en la referencia 06.

## detalles de libatspi que hay que imitar

- cada atajo se registra cuatro veces: normal, con bloqueo numérico, con bloqueo de mayúsculas y con ambos.
- los cambios de atajos se agrupan con un temporizador de 10 milisegundos antes de llamar a `SetKeyGrabs`.
- no se pueden mapear modificadores por keycode, solo por keysym.
- el mapeo de bloqueo numérico es una aproximación: el código dice que no hay forma de obtener el modificador correcto.
- los modificadores virtuales se llevan del lado del lector a partir de `KeyEvent`.

## diferencias entre compositores

- mutter: implementa teclado y puntero. `QueryPointer` puede devolver nombre de bus y ruta de ventana.
- kwin: implementa teclado y puntero en `src/a11ymanager.cpp`, con copyright de 2025. `QueryPointer` devuelve solo `pid`, y la posición es relativa a `bufferGeometry`. Verificado con KWin 6.3.6 en Debian 13: el monitor funciona, y el ejecutable queda oculto para el usuario por `cap_sys_nice` (decisión 0113).
- niri 26.04: implementa `KeyboardMonitor` desde la versión 25.08 y publica su interfaz por AccessKit. Verificado el 2026-12-23 en Fedora 45: retiene todas las teclas del comando. Sin placa de video no arranca solo. Pruebas y [decisión 0124](../decisiones/0124-cosmic-and-niri.md).
- COSMIC 1.12.0: implementa `KeyboardMonitor`, sin parches. Verificado el 2026-12-23 en Fedora 45. Retiene solo las combinaciones declaradas en `SetKeyGrabs`, las compara con el estado de los bloqueos y manda el símbolo que ellos producen, así que el lector las declara todas. El doble toque de Insert no llega a la aplicación. Archivos, Editor, Terminal y el panel no traen AccessKit; Ajustes y el lanzador publican una ventana vacía. Pruebas.
- Sway 1.10.1 y Hyprland 0.55.2: no ofrecen `KeyboardMonitor`. Verificado el 2026-12-23: BlindText sirve su propio monitor con evdev y uinput si está instalada la regla udev, y sigue la distribución que el compositor entrega por `wl_keyboard`. Hyprland deja a sus aplicaciones sin teclado al volver de otra terminal hasta que llega una tecla; el lector se la adelanta. Pruebas y [decisión 0120](../decisiones/0120-own-keyboard-monitor.md).
- Xfce 4.20 sobre Xorg: tampoco ofrece `KeyboardMonitor`. Verificado el 2026-12-23 con el monitor propio. Xfce fija su distribución de teclado después de que arranca el lector, así que BlindText la vuelve a leer del servidor X11 cuando cambia. Pruebas.

## portales de escritorio

estas interfaces no reemplazan al monitor de teclado, pero sirven para otros fines.

`org.freedesktop.portal.GlobalShortcuts`:

- `CreateSession`, `BindShortcuts`, `ListShortcuts`, `ConfigureShortcuts`, señales `Activated`, `Deactivated`, `ShortcutsChanged`.
- sirve para atajos globales con permiso del usuario. no sirve para el modo navegación: no permite capturar teclas sueltas ni mirar todo el teclado.

`org.freedesktop.portal.InputCapture`:

- `CreateSession`, `CreateSession2`, `Start`, `GetZones`, `SetPointerBarriers`, `Enable`, `Disable`, `Release`, `ConnectToEIS`, señales `Disabled`, `Activated`, `Deactivated`, `ZonesChanged`.
- Entrega por EIS/libei receiver, con consentimiento y activación decidida por el compositor. Evaluado en f08.042: las barreras de puntero no garantizan un monitor global inmediato para el lector; no se adopta como vía principal. [Evaluación y fuentes](../decisiones/0030-alternativas-entrada-eis.md).

`org.freedesktop.portal.Realtime`:

- `MakeThreadRealtimeWithPID`, `MakeThreadHighPriorityWithPID`, propiedades `MaxRealtimePriority`, `MinNiceLevel`, `RTTimeUSecMax`.
- da prioridad de tiempo real a hilos desde un sandbox. detalle en la referencia 13.

## el futuro: newton

newton es la arquitectura nueva de accesibilidad nativa de wayland, propuesta por matt campbell para la fundación gnome y descrita en `devel-docs/new-protocol.rst`.

- at-spi es por consulta: el lector pregunta y la aplicación responde. newton es por empuje: la aplicación manda el árbol completo y los cambios, y el lector guarda una copia local.
- el lector solo le pide cosas a la aplicación para actuar: mover el foco, activar algo.
- hay un árbol por superficie, no por aplicación, y las coordenadas son relativas a la superficie.
- el foco global lo informa el compositor, no la aplicación.
- la inspiración directa es la arquitectura interna de chromium y el cache the world de firefox.
- ventaja enorme: el lector responde aunque la aplicación esté colgada, porque consulta su copia.
- el esquema se basa en accesskit, un proyecto en rust.

estado encontrado:

- prototipos para accesskit, orca y mutter. protocolo sin cerrar a fines de 2024.
- gtk ya trae `gtk/a11y/gtkaccesskitcontext.c` y `GTK_A11Y=accesskit`.
- en codeberg existe `WaylandNewton/orca`, con el commit `Basic newton support` del 2026-08-23, que pide compilar mutter desde la rama newton de campbell. es un prototipo.
- no encontré anuncio oficial de 2026 sobre el protocolo cerrado.

decisión: blindtext se apoya en at-spi hoy, pero su espejo local ya imita a newton. cuando newton madure, entra como una fuente más detrás del mismo puerto.

## comprobado en gnome real, 2026-11-02

- gnome 48.7 headless en la vm: `KeyboardMonitor` responde tras reclamar `org.gnome.Orca.KeyboardMonitor`, y da `AccessDenied` sin reclamarlo.
- `PointerLocator` no existe en mutter 48.7.

## libei como alternativa de reinyección

Evaluado f08.043: sender EIS puede sustituir la salida uinput donde el compositor y RemoteDesktop lo autoricen, pero no aporta captura de hardware ni traspaso atómico. Códigos evdev, keymap y estado de teclas siguen siendo responsabilidad del recorrido. No se implementó ni se atribuye compatibilidad funcional. [Decisión y fuentes](../decisiones/0030-alternativas-entrada-eis.md).
