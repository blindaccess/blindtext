# referencia 10: gtk, qt y demás toolkits

fuentes leídas el 2026-11-01: `devel-docs/toolkits.rst` y `devel-docs/architecture.rst` de at-spi2-core, `gtk/a11y/` y `gtk/gtkatcontext.c` de gtk rama main, `src/gui/accessible/linux/` de qtbase rama dev.

## dos familias

toolkits que hablan at-spi directo:

- gtk4: `gtk/a11y/gtkatspi*.c`.
- qt5 y qt6: `src/gui/accessible/linux/`.
- webkit: `Source/WebCore/accessibility/atspi`.

toolkits que pasan por atk y atk-adaptor:

- gtk2 y gtk3.
- gnome-shell, por `St` y cally en mutter.
- firefox: `accessible/atk`.
- chromium: `ui/accessibility/platform/*auralinux*`.
- libreoffice: `vcl/unx/gtk3/a11y`.
- java swing: por `java-atk-wrapper`.

la diferencia importa: atk-adaptor da conexión directa y propiedades dentro del evento; gtk4 y qt no.

Medido el 2026-12-14: GTK4 4.18.6 y Qt 6.8.2 dejaron vacío el diccionario de propiedades en todos sus eventos, aunque el lector pidió `Name`, `Description` y `Parent` en `RegisterEvent`. GNOME Shell, que pasa por at-spi2-atk, tampoco las mandó. Captura.

## gtk4

- variable `GTK_A11Y`, valores: `accesskit`, `atspi`, `test`, `none`, `help`.
- `GetApplicationBusAddress` devuelve la dirección del bus común, no un socket propio.
- implementa `Cache` en `gtkatspicache.c`.
- las aplicaciones se registran con `Socket.Embed`.
- escucha `EventListenerRegistered` para emitir solo lo pedido.
- ya tiene backend accesskit, base de newton.

## gtk3

- pasa por atk, con conexión directa de atk-adaptor.
- `NO_AT_BRIDGE` apaga el puente.

## qt

- activación en `dbusconnection.cpp`: `QT_LINUX_ACCESSIBILITY_ALWAYS_ON` fuerza, y si no mira `ScreenReaderEnabled` o `IsEnabled` de `org.a11y.Status`.
- `Cache.GetItems` usa la firma vieja `a((so)(so)(so)a(so)assusau)`.
- `GetApplicationBusAddress` está declarado pero no implementado.
- `qspimatchrulematcher.cpp` implementa `Collection`.
- orca tiene ajustes en `src/orca/scripts/toolkits/Qt`.

## webkit

- sin atk. orca tiene `src/orca/scripts/toolkits/WebKitGTK`.

## servo

- orca 51 ya tiene `src/orca/scripts/toolkits/Servo`: es una clase vacía que aplica sus reglas comunes de la web.
- Servo 0.9.0 publica su ventana solo con `--pref=accessibility_enabled` y si `org.a11y.Status` tiene `ScreenReaderEnabled`, que at-spi2-core 2.62.2 no ofrece. Pruebas.

## escritorio y aplicaciones con reglas propias en orca

`src/orca/scripts/apps/`: `Thunderbird`, `evolution`, `gajim`, `gnome-shell`, `kwin`, `notification-daemon`, `pidgin`, `smuxi-frontend-gnome`, `soffice`, `xfwm4`. además `src/orca/scripts/terminal`, `src/orca/scripts/switcher` y `src/orca/scripts/sleepmode`.

## sandbox

las aplicaciones en flatpak llegan al bus de accesibilidad por un proxy. blindtext debe probarlas aparte: el proxy agrega un salto y puede filtrar nombres. también hay que probar conexión directa dentro del sandbox.

## cómo activar todo en una sesión

- `org.a11y.Status.IsEnabled` en verdadero.
- gsettings `org.gnome.desktop.interface toolkit-accessibility` en verdadero, para versiones viejas.
- gsettings `org.gnome.desktop.a11y.applications screen-reader-enabled` en verdadero, para que gnome levante el lector. cuidado: gnome-session arranca orca con esta clave (`orca-autostart.desktop`). qué reacciona a cada clave, medido: decisión d28.
- `at-spi-bus-launcher --launch-immediately`, desde `at-spi-dbus-bus.desktop`.
- variables para aplicaciones viejas: `GNOME_ACCESSIBILITY=1`, `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1`, `ACCESSIBILITY_ENABLED=1`.
