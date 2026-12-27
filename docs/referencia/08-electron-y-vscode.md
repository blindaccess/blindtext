# referencia 08: electron y vscode

fuentes leídas el 2026-11-01: `electron/electron` rama main, versión publicada 45.2.1 del 2026-10-31: `docs/tutorial/accessibility.md`, `docs/api/app.md`, `docs/api/browser-window.md`, `docs/api/menu-item.md`, `docs/api/command-line-switches.md`, `docs/breaking-changes.md`, `shell/browser/api/electron_api_app.cc`. `microsoft/vscode` rama main y `microsoft/vscode-docs`: `docs/configure/accessibility/accessibility.md`, `src/vs/workbench/services/accessibility/electron-browser/accessibilityService.ts`, `src/vs/platform/environment/node/argv.ts`, `src/vs/code/electron-main/app.ts`, `src/vs/workbench/contrib/accessibility/browser/accessibilityConfiguration.ts`.

## vscode está hecho en electron

vscode es una aplicación electron, y electron es chromium más node. en linux la cadena es esta:

html y aria en el proceso de la página, árbol de blink, navegador, `AXPlatformNodeAuraLinux`, atk, atk-bridge, at-spi por d-bus, lector.

electron no agrega ningún endpoint propio de lectura en linux. las etiquetas se leen con los mismos métodos de la referencia 02, y la activación es la de la referencia 07. todo lo que dice esa referencia sobre `IsOrcaProcess` aplica a vscode, slack, discord y cualquier otra aplicación electron.

`ToolkitName` llega como `Chromium`, así que el lector no distingue electron por toolkit: distingue por nombre de aplicación.

## api de accesibilidad de electron

la documentación marca todo esto como macos y windows. el código en `electron_api_app.cc` no tiene condición de plataforma en el enlace de estos métodos, pero solo los puede llamar la propia aplicación, no un lector externo.

- `app.isAccessibilitySupportEnabled()`: verdadero si el modo contiene `kAXModeComplete`.
- `app.setAccessibilitySupportEnabled(enabled)`: activa o apaga. se llama después de `ready`. prende `nativeAPIs`, `webContents`, `inlineTextBoxes` y `extendedProperties`.
- `app.getAccessibilitySupportFeatures()`: lista lo activo.
- `app.setAccessibilitySupportFeatures(features)`: activa una lista exacta. lista vacía apaga todo.
- `app.accessibilitySupportEnabled`: propiedad equivalente.
- evento `accessibility-support-changed`: lleva un verdadero o falso.

valores de funciones: `nativeAPIs`, `webContents`, `inlineTextBoxes`, `extendedProperties`, `screenReader`, `html`, `labelImages`, `pdfPrinting`.

## etiquetas propias de electron

- `win.accessibleTitle`: título alternativo solo para lectores de pantalla.
- `accessibleTitle` en `webPreferences`: lo mismo al crear la ventana.
- `menuItem.accessibilityLabel`: solo macos.
- en el resto, las etiquetas son html y aria normales.

## lo que no existe en linux

macos tiene el atributo `AXManualAccessibility`: un lector externo lo escribe en la aplicación y electron activa el árbol. no hay equivalente en linux. la tabla de activación externa en linux queda así:

- `--force-renderer-accessibility` en la línea de comandos.
- `ACCESSIBILITY_ENABLED=1` en el entorno, que solo abre la primera llave.
- que chromium detecte un proceso llamado `orca`.

## wayland en electron

- `--ozone-platform=wayland`, `--ozone-platform=x11`, `--ozone-platform=auto`.
- el valor por defecto pasó a `auto`: en una sesión wayland electron corre como cliente wayland nativo.
- la variable `ELECTRON_OZONE_PLATFORM_HINT` se eliminó.
- para forzar xwayland: `--ozone-platform=x11`.

## vscode en linux

el código lo dice con todas las letras, en `accessibilityService.ts`: en linux no se detecta automáticamente un lector de pantalla. por eso existe `LinuxAccessibilityContribution`: cuando el modo lector está activo, escribe `force-renderer-accessibility: true` en `argv.json`.

la documentación agrega lo siguiente para linux:

- poner `"editor.accessibilitySupport": "on"`.
- también se activa con el comando `Show Accessibility Help` y `Ctrl+E`.
- si orca sigue mudo, definir `ACCESSIBILITY_ENABLED=1`.

valores de `editor.accessibilitySupport`: `on`, `off`, `auto`. en modo lector se apagan funciones como el plegado y el minimapa.

`argv.ts` declara la opción `force-renderer-accessibility`, y `app.ts` reenvía el evento de electron como `vscode:accessibilitySupportChanged` a cada ventana.

para que blindtext funcione con vscode sin que el usuario toque nada, el instalador deja:

- `~/.vscode/argv.json` con `"force-renderer-accessibility": true`. en compilaciones libres la carpeta es `~/.vscode-oss/`.
- `editor.accessibilitySupport` en `on`.

## funciones de accesibilidad de vscode que el lector debe aprovechar

- ayuda de accesibilidad y vista accesible: `accessibility.accessibleView.closeOnKeyPress`, `accessibility.hideAccessibleView`.
- señales sonoras y anuncios: `accessibility.signals.*`, con opciones en `accessibility.signalOptions.*`, por ejemplo `accessibility.signalOptions.volume`, `accessibility.signalOptions.debouncePositionChanges` y demoras por tipo.
- señales relevantes: `lineHasError`, `lineHasWarning`, `lineHasBreakpoint`, `lineHasFoldedArea`, `lineHasInlineSuggestion`, `diffLineInserted`, `diffLineDeleted`, `diffLineModified`, `format`, `clear`, `codeActionTriggered`, `codeActionApplied`, `chatRequestSent`, `chatResponseReceived`.
- nivel de detalle: `accessibility.verbosity.*`, por área: `terminal`, `diffEditor`, `panelChat`, `inlineChat`, `editor`, `hover`, `notification`, `debug`, `find`, `notebook`, `sourceControl`, entre otras.
- terminal: integración con la consola, navegación por comandos y vista accesible del búfer.
- depuración y consola interactiva: `accessibility.debugWatchVariableAnnouncements`, `accessibility.replEditor.readLastExecutionOutput`.

vscode ya emite anuncios por regiones vivas de aria, y esos llegan como eventos de `children-changed` y `text-changed` en un contenedor con `container-live`. el lector los trata por el flujo de regiones vivas.

## cómo se lee el editor

el editor monaco expone al lector un área de texto oculta con una porción del documento. el texto llega por `Text` en un objeto de edición, y el cursor llega por `text-caret-moved`. el plan incluye medir esto con archivos grandes, porque es donde más se nota la latencia al programar.
