# referencia 09: firefox y thunderbird

fuentes leídas de `mozilla-firefox/firefox` rama main el 2026-11-01: `accessible/docs/Architecture.md`, `accessible/docs/DocumentAccessibilityLifecycle.md`, `accessible/atk/Platform.cpp`, `accessible/atk/AccessibleWrap.cpp`, `accessible/atk/UtilInterface.cpp`, `accessible/atk/nsStateMap.h`.

## arquitectura

- el árbol accesible se arma en cada proceso de contenido.
- para responder rápido, ese árbol se guarda en caché en el proceso padre. el proyecto se llamó cache the world.
- el lector solo habla con el proceso padre, y ve la interfaz de firefox y las pestañas como un árbol unificado.
- `LocalAccessible` son nodos del proceso actual y `RemoteAccessible` son nodos copiados.
- `AccessibleWrap` es la parte propia de cada plataforma. en linux son objetos atk y `MaiAtkObject`.

## cómo se activa en linux

`a11y::ShouldA11yBeEnabled` en `accessible/atk/Platform.cpp`, en este orden:

- `PlatformDisabledState`: la preferencia de firefox puede forzar apagado o encendido.
- variable `GNOME_ACCESSIBILITY`: número distinto de cero activa.
- propiedad `IsEnabled` de `org.a11y.Status`, por un proxy d-bus.
- gsettings `org.gnome.desktop.interface toolkit-accessibility`.

a diferencia de chromium, firefox vigila la propiedad en vivo: `A11yBusProxyPropertyChanged` escucha `g-properties-changed` y llama a `StartAccessibility` cuando pasa a verdadero. si el lector arranca después, firefox se activa solo. no busca procesos por nombre.

desde at-spi2-core 2.61.0 esa propiedad se prende sola cuando un lector registra eventos. por eso firefox funciona con blindtext sin trucos.

carga el puente con `atk_bridge_adaptor_init`.

## señales que emite

de `AccessibleWrap.cpp`: `load_complete`, `reload`, `load_stopped`, `text_selection_changed`, `selection_changed`, `text-attributes-changed`, `text_caret_moved`, `notification`, más inserción y borrado de texto, y `children-changed`.

cambios de estado por `atk_object_notify_state_change`, con la tabla `gAtkStateMap` de `nsStateMap.h`.

## detalle importante: el sufijo `:system`

firefox marca los cambios que no vinieron del usuario con `NON_USER_EVENT`, valor `:system`. por eso llegan cadenas como `object:text-changed:insert:system`. `atk-adaptor/event.c` tiene un comentario sobre esto. el lector tiene que separar ese sufijo: sirve para distinguir lo que escribió el usuario de lo que cambió solo.

## interfaces implementadas

en `accessible/atk/`: `nsMaiInterfaceAction.cpp`, `nsMaiInterfaceComponent.cpp`, `nsMaiInterfaceDocument.cpp`, `nsMaiInterfaceEditableText.cpp`, `nsMaiInterfaceHyperlinkImpl.cpp`, `nsMaiInterfaceHypertext.cpp`, `nsMaiInterfaceImage.cpp`, `nsMaiInterfaceSelection.cpp`, `nsMaiInterfaceTable.cpp`, `nsMaiInterfaceTableCell.cpp`, `nsMaiInterfaceText.cpp`, `nsMaiInterfaceValue.cpp`.

`DOMtoATK.cpp` convierte el texto del dom al que entrega atk.

## lo que orca corrige para gecko

`src/orca/scripts/toolkits/Gecko/script.py` reescribe `_on_focused_changed` y `_on_showing_changed`. orca 51 corrigió además la unión de líneas por un error de escalado de gecko. el resto va por la lógica común de web.

thunderbird usa el mismo motor, y orca le suma `src/orca/scripts/apps/Thunderbird`.

## ventajas para el diseño

gecko y chromium ya guardan el árbol completo en el proceso principal. eso significa que las consultas no esperan al proceso de la página. si el lector usa la conexión directa de atk-adaptor, la consulta va al proceso principal sin pasar por el bus.
