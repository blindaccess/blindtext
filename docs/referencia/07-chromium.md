# referencia 07: chromium y chrome

fuentes leídas de `chromium/chromium` rama main el 2026-11-01: `docs/accessibility/overview.md`, `docs/accessibility/browser/how_a11y_works.md` partes 1 a 3, `content/browser/accessibility/browser_accessibility_state_impl.cc`, `content/browser/accessibility/browser_accessibility_state_impl_auralinux.cc`, `ui/accessibility/platform/atk_util_auralinux.cc`, `ui/accessibility/platform/ax_platform_node_auralinux.cc`, `ui/accessibility/ax_mode.h`, `ui/accessibility/ax_enums.mojom`, `ui/accessibility/accessibility_switches.cc`. también el protocolo de herramientas de desarrollo y core-aam de w3c.

## cómo llega una etiqueta html al lector

1. blink calcula el nombre accesible de cada nodo, por ejemplo desde `aria-label`, `aria-labelledby`, `label` o `title`. eso guarda también de dónde salió el nombre, en los enum `NameFrom` y `DescriptionFrom`.
2. el proceso de la página serializa el árbol accesible y lo empuja al proceso del navegador. el navegador guarda una copia completa.
3. `AXPlatformNodeAuraLinux` traduce cada nodo a un objeto atk.
4. atk-bridge convierte atk a at-spi por d-bus.
5. el lector lee `Accessible.Name`, `Accessible.Description`, `Accessible.GetAttributes` y `Text`.

conclusión: chromium no tiene un endpoint propio en linux. todo sale por las interfaces de la referencia 02. lo mismo vale para electron y vscode.

chromium identifica su toolkit como `Chromium` en `ToolkitName`.

## cuándo se activa la accesibilidad

hay dos llaves distintas, y las dos tienen que estar abiertas.

### primera llave: que exista atk

`AtkUtilAuraLinux::ShouldEnableAccessibility` decide una sola vez al iniciar, en este orden:

- variables `ACCESSIBILITY_ENABLED`, `GNOME_ACCESSIBILITY`, `QT_ACCESSIBILITY`. valor `1` activa, valor `0` apaga.
- si `CHROME_HEADLESS=1`, no activa.
- propiedad `IsEnabled` de `org.a11y.Status`.
- gsettings `org.gnome.desktop.interface toolkit-accessibility`.

consecuencia: si el lector arranca después que chromium, chromium no aparece hasta reiniciarlo.

### segunda llave: el modo del árbol

aunque atk esté activo, la página puede exponer solo lo básico. los bits de `ui/accessibility/ax_mode.h`:

- `kNativeAPIs`, bit 0: integración con la api del sistema.
- `kWebContents`, bit 1: árbol de la página.
- `kInlineTextBoxes`, bit 2: cajas de texto en línea.
- `kExtendedProperties`, bit 3: propiedades extendidas.
- `kHTML`, bit 4: atributos html.
- `kHTMLMetadata`, bit 5: metadatos html.
- `kLabelImages`, bit 6: descripción automática de imágenes.
- `kPDFPrinting`, bit 7: impresión de pdf.
- `kAnnotateMainNode`, bit 8: anotar el nodo principal.
- `kFromPlatform`, bit 9: pedido desde el sistema.
- `kScreenReader`, bit 10: hay un lector de pantalla.
- `kNativeAdaptedWebContents`, bit 11: contenido adaptado.

paquetes: `kAXModeBasic` es `kNativeAPIs` más `kWebContents`. `kAXModeComplete` suma `kInlineTextBoxes` y `kExtendedProperties`. también existen `kAXModeFormControls`, `kAXModeOnScreen` y `kAXModeWebContentsOnly`.

el uso de la api sube el modo de a poco: `kAXModeBasic` primero, y después `kInlineTextBoxes`, `kExtendedProperties` o `kHTML` según lo que se consulte.

## detección del lector: dato crítico

`browser_accessibility_state_impl_auralinux.cc` busca a orca por nombre de proceso. no hay otro mecanismo en linux.

- recorre `/proc`, solo procesos del mismo usuario.
- función `IsOrcaProcess`: es orca si algún argumento de `/proc/<pid>/cmdline` es exactamente `orca`, o si `/proc/<pid>/comm` es `orca`.
- si lo encuentra, activa `kAXModeComplete`, `kScreenReader` y `kFromPlatform`.
- si no lo encuentra, no activa nada más.
- el chequeo corre cuando cambia `kExtendedProperties` o cuando llega una acción del lector, no en un temporizador.

qué significa para blindtext: con un nombre de proceso propio, chromium no da el árbol completo. el readme de orca lo confirma: `python3-setproctitle` se necesita para que los navegadores basados en chromium activen la accesibilidad completa sin `--force-renderer-accessibility`.

salidas posibles, todas en el plan:

- agregar un argumento de línea de comandos que sea exactamente `orca` al proceso de blindtext. como se compara cada argumento, `blindtext --compatibilidad orca` ya alcanza, sin tocar `comm`.
- forzar por aplicación con `--force-renderer-accessibility`.
- proponer a chromium una detección general.

## interruptores

- `--force-renderer-accessibility`: sin valor usa el paquete de lector y permite cambios.
- `--force-renderer-accessibility=basic`.
- `--force-renderer-accessibility=form-controls`.
- `--force-renderer-accessibility=complete`.
- `--force-renderer-accessibility=screen-reader`.
- `--force-renderer-accessibility=on-screen`.
- `--disable-renderer-accessibility`: apaga todo y gana sobre el anterior.
- con un paquete explícito, el modo queda fijo y no se permiten cambios.

## señales atk que emite

de `ax_platform_node_auralinux.cc`: `activate`, `deactivate`, `focus-event`, `children-changed::add`, `children-changed::remove`, `column-reordered`, `row-reordered`, `selection-changed`, `text-caret-moved`, `text-insert`, `text-selection-changed`, `text-attributes-changed`, `minimize`, `restore`, `notification`.

cambios de estado por `atk_object_notify_state_change`: `CHECKED`, `ENABLED`, `SENSITIVE`, `BUSY`, `EXPANDED`, `SHOWING`, `ACTIVE`, `FOCUSED`, entre otros.

## interfaces que implementa

componente, acción, documento, imagen, valor, hipertexto, hiperenlace, texto, selección, tabla, celda de tabla, más las de objeto. `GetTextSelections` existe en documento.

## atributos de objeto según core-aam

estos pares llegan por `GetAttributes`, y son la forma en que el lector sabe cosas de aria:

`xml-roles`, `level`, `posinset`, `setsize`, `colcount`, `colindex`, `colindextext`, `colspan`, `rowcount`, `rowindex`, `rowindextext`, `rowspan`, `live`, `atomic`, `relevant`, `container-live`, `container-atomic`, `container-relevant`, `container-live-role`, `autocomplete`, `haspopup`, `current`, `invalid`, `keyshortcuts`, `placeholder-text`, `roledescription`, `sort`, `valuetext`, `grabbed`, `dropeffect`, `hidden`, `checkable`, `text-input-type`, `text-position`, `braillelabel`, `brailleroledescription`, `event-from-user-input`.

valores de `xml-roles` que importan para puntos de referencia y roles sin equivalente: `banner`, `complementary`, `contentinfo`, `main`, `navigation`, `region`, `search`, `form`, `article`, `feed`, `figure`, `log`, `marquee`, `timer`, `switch`, `searchbox`, `table`, `grid`, `heading`, `code`, `comment`, `definition`, `deletion`, `insertion`, `emphasis`, `strong`, `mark`, `suggestion`, `term`, `time`, `sectionheader`, `sectionfooter`.

## atributos de texto

en `ax_platform_node_auralinux.cc`: `background-color`, `color`, `font-family`, `font-size`, `font-style`, `invalid`, `language`, `text-line-through-style`, `text-position`, `text-underline-style`, `writing-mode`.

## herramientas

- `chrome://accessibility`: muestra el modo y el árbol.
- `ui/accessibility/platform/inspect/`: volcado de árbol en pruebas.

## canal alternativo: protocolo de herramientas de desarrollo

dominio `Accessibility`, marcado experimental, versión de protocolo 1.3. requiere arrancar con `--remote-debugging-port`, así que no es para uso diario. sirve para diagnóstico y para pruebas de paridad.

- comandos: `enable`, `disable`, `getPartialAXTree`, `getFullAXTree`, `getRootAXNode`, `getAXNodeAndAncestors`, `getChildAXNodes`, `queryAXTree`.
- eventos: `loadComplete`, `nodesUpdated`.
- tipos: `AXNodeId`, `AXValueType`, `AXValueSourceType`, `AXValueNativeSourceType`, `AXValueSource`, `AXRelatedNode`, `AXProperty`, `AXValue`, `AXPropertyName`, `AXNode`.

## lo que orca corrige para chromium

`src/orca/scripts/toolkits/Chromium/script.py` reescribe: `_on_caret_moved`, `_on_children_added`, `_on_children_removed`, `_on_focused_changed`, `_on_selected_changed`, `_on_text_selection_changed`, `_on_window_activated`. toda la lógica común de web vive en `src/orca/scripts/web/`, unas 6.900 líneas. es la parte más cara de portar.

## documentos internos útiles

`how_a11y_works_2.md` explica por qué chromium guarda el árbol completo en el navegador: el enfoque de reenviar cada pregunta al proceso de la página fracasó. `how_a11y_works_3.md` cubre eventos, `AXEventGenerator`, acciones, prueba de posición, coordenadas relativas, cajas de texto e iframes.
