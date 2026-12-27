# referencia 04: enumeraciones de at-spi

fuente: `atspi/atspi-constants.h` de at-spi2-core 2.62.0, commit `98a7248`. los valores numéricos se calcularon desde el encabezado y son los que viajan por el cable.

## roles

valor, nombre del encabezado y texto hablado propuesto en español. el texto final vive en el módulo único de mensajes.

- 0: `ATSPI_ROLE_INVALID`: inválido.
- 1: `ATSPI_ROLE_ACCELERATOR_LABEL`: etiqueta de atajo.
- 2: `ATSPI_ROLE_ALERT`: alerta.
- 3: `ATSPI_ROLE_ANIMATION`: animación.
- 4: `ATSPI_ROLE_ARROW`: flecha.
- 5: `ATSPI_ROLE_CALENDAR`: calendario.
- 6: `ATSPI_ROLE_CANVAS`: lienzo.
- 7: `ATSPI_ROLE_CHECK_BOX`: casilla de verificación.
- 8: `ATSPI_ROLE_CHECK_MENU_ITEM`: elemento de menú con casilla.
- 9: `ATSPI_ROLE_COLOR_CHOOSER`: selector de color.
- 10: `ATSPI_ROLE_COLUMN_HEADER`: encabezado de columna.
- 11: `ATSPI_ROLE_COMBO_BOX`: cuadro combinado.
- 12: `ATSPI_ROLE_DATE_EDITOR`: editor de fecha.
- 13: `ATSPI_ROLE_DESKTOP_ICON`: icono de escritorio.
- 14: `ATSPI_ROLE_DESKTOP_FRAME`: escritorio.
- 15: `ATSPI_ROLE_DIAL`: dial.
- 16: `ATSPI_ROLE_DIALOG`: diálogo.
- 17: `ATSPI_ROLE_DIRECTORY_PANE`: panel de carpetas.
- 18: `ATSPI_ROLE_DRAWING_AREA`: área de dibujo.
- 19: `ATSPI_ROLE_FILE_CHOOSER`: selector de archivos.
- 20: `ATSPI_ROLE_FILLER`: relleno.
- 21: `ATSPI_ROLE_FOCUS_TRAVERSABLE`: recorrible con foco.
- 22: `ATSPI_ROLE_FONT_CHOOSER`: selector de fuente.
- 23: `ATSPI_ROLE_FRAME`: ventana.
- 24: `ATSPI_ROLE_GLASS_PANE`: panel de vidrio.
- 25: `ATSPI_ROLE_HTML_CONTAINER`: contenedor html.
- 26: `ATSPI_ROLE_ICON`: icono.
- 27: `ATSPI_ROLE_IMAGE`: imagen.
- 28: `ATSPI_ROLE_INTERNAL_FRAME`: ventana interna.
- 29: `ATSPI_ROLE_LABEL`: etiqueta.
- 30: `ATSPI_ROLE_LAYERED_PANE`: panel en capas.
- 31: `ATSPI_ROLE_LIST`: lista.
- 32: `ATSPI_ROLE_LIST_ITEM`: elemento de lista.
- 33: `ATSPI_ROLE_MENU`: menú.
- 34: `ATSPI_ROLE_MENU_BAR`: barra de menús.
- 35: `ATSPI_ROLE_MENU_ITEM`: elemento de menú.
- 36: `ATSPI_ROLE_OPTION_PANE`: panel de opciones.
- 37: `ATSPI_ROLE_PAGE_TAB`: pestaña.
- 38: `ATSPI_ROLE_PAGE_TAB_LIST`: lista de pestañas.
- 39: `ATSPI_ROLE_PANEL`: panel.
- 40: `ATSPI_ROLE_PASSWORD_TEXT`: campo de contraseña.
- 41: `ATSPI_ROLE_POPUP_MENU`: menú emergente.
- 42: `ATSPI_ROLE_PROGRESS_BAR`: barra de progreso.
- 43: `ATSPI_ROLE_BUTTON`: botón.
- 44: `ATSPI_ROLE_RADIO_BUTTON`: botón de opción.
- 45: `ATSPI_ROLE_RADIO_MENU_ITEM`: elemento de menú de opción.
- 46: `ATSPI_ROLE_ROOT_PANE`: panel raíz.
- 47: `ATSPI_ROLE_ROW_HEADER`: encabezado de fila.
- 48: `ATSPI_ROLE_SCROLL_BAR`: barra de desplazamiento.
- 49: `ATSPI_ROLE_SCROLL_PANE`: panel con desplazamiento.
- 50: `ATSPI_ROLE_SEPARATOR`: separador.
- 51: `ATSPI_ROLE_SLIDER`: control deslizante.
- 52: `ATSPI_ROLE_SPIN_BUTTON`: campo numérico.
- 53: `ATSPI_ROLE_SPLIT_PANE`: panel dividido.
- 54: `ATSPI_ROLE_STATUS_BAR`: barra de estado.
- 55: `ATSPI_ROLE_TABLE`: tabla.
- 56: `ATSPI_ROLE_TABLE_CELL`: celda.
- 57: `ATSPI_ROLE_TABLE_COLUMN_HEADER`: encabezado de columna.
- 58: `ATSPI_ROLE_TABLE_ROW_HEADER`: encabezado de fila.
- 59: `ATSPI_ROLE_TEAROFF_MENU_ITEM`: elemento de menú desprendible.
- 60: `ATSPI_ROLE_TERMINAL`: terminal.
- 61: `ATSPI_ROLE_TEXT`: texto.
- 62: `ATSPI_ROLE_TOGGLE_BUTTON`: botón de alternancia.
- 63: `ATSPI_ROLE_TOOL_BAR`: barra de herramientas.
- 64: `ATSPI_ROLE_TOOL_TIP`: mensaje emergente.
- 65: `ATSPI_ROLE_TREE`: árbol.
- 66: `ATSPI_ROLE_TREE_TABLE`: tabla en árbol.
- 67: `ATSPI_ROLE_UNKNOWN`: desconocido.
- 68: `ATSPI_ROLE_VIEWPORT`: vista.
- 69: `ATSPI_ROLE_WINDOW`: ventana.
- 70: `ATSPI_ROLE_EXTENDED`: extendido.
- 71: `ATSPI_ROLE_HEADER`: encabezado.
- 72: `ATSPI_ROLE_FOOTER`: pie.
- 73: `ATSPI_ROLE_PARAGRAPH`: párrafo.
- 74: `ATSPI_ROLE_RULER`: regla.
- 75: `ATSPI_ROLE_APPLICATION`: aplicación.
- 76: `ATSPI_ROLE_AUTOCOMPLETE`: autocompletado.
- 77: `ATSPI_ROLE_EDITBAR`: barra de edición.
- 78: `ATSPI_ROLE_EMBEDDED`: objeto incrustado.
- 79: `ATSPI_ROLE_ENTRY`: campo de texto.
- 80: `ATSPI_ROLE_CHART`: gráfico.
- 81: `ATSPI_ROLE_CAPTION`: leyenda.
- 82: `ATSPI_ROLE_DOCUMENT_FRAME`: documento.
- 83: `ATSPI_ROLE_HEADING`: título.
- 84: `ATSPI_ROLE_PAGE`: página.
- 85: `ATSPI_ROLE_SECTION`: sección.
- 86: `ATSPI_ROLE_REDUNDANT_OBJECT`: objeto redundante.
- 87: `ATSPI_ROLE_FORM`: formulario.
- 88: `ATSPI_ROLE_LINK`: enlace.
- 89: `ATSPI_ROLE_INPUT_METHOD_WINDOW`: ventana de método de entrada.
- 90: `ATSPI_ROLE_TABLE_ROW`: fila.
- 91: `ATSPI_ROLE_TREE_ITEM`: elemento de árbol.
- 92: `ATSPI_ROLE_DOCUMENT_SPREADSHEET`: hoja de cálculo.
- 93: `ATSPI_ROLE_DOCUMENT_PRESENTATION`: presentación.
- 94: `ATSPI_ROLE_DOCUMENT_TEXT`: documento de texto.
- 95: `ATSPI_ROLE_DOCUMENT_WEB`: documento web.
- 96: `ATSPI_ROLE_DOCUMENT_EMAIL`: correo.
- 97: `ATSPI_ROLE_COMMENT`: comentario.
- 98: `ATSPI_ROLE_LIST_BOX`: cuadro de lista.
- 99: `ATSPI_ROLE_GROUPING`: grupo.
- 100: `ATSPI_ROLE_IMAGE_MAP`: mapa de imagen.
- 101: `ATSPI_ROLE_NOTIFICATION`: notificación.
- 102: `ATSPI_ROLE_INFO_BAR`: barra de información.
- 103: `ATSPI_ROLE_LEVEL_BAR`: barra de nivel.
- 104: `ATSPI_ROLE_TITLE_BAR`: barra de título.
- 105: `ATSPI_ROLE_BLOCK_QUOTE`: cita.
- 106: `ATSPI_ROLE_AUDIO`: audio.
- 107: `ATSPI_ROLE_VIDEO`: video.
- 108: `ATSPI_ROLE_DEFINITION`: definición.
- 109: `ATSPI_ROLE_ARTICLE`: artículo.
- 110: `ATSPI_ROLE_LANDMARK`: punto de referencia.
- 111: `ATSPI_ROLE_LOG`: registro.
- 112: `ATSPI_ROLE_MARQUEE`: marquesina.
- 113: `ATSPI_ROLE_MATH`: matemática.
- 114: `ATSPI_ROLE_RATING`: calificación.
- 115: `ATSPI_ROLE_TIMER`: temporizador.
- 116: `ATSPI_ROLE_STATIC`: texto estático.
- 117: `ATSPI_ROLE_MATH_FRACTION`: fracción.
- 118: `ATSPI_ROLE_MATH_ROOT`: raíz.
- 119: `ATSPI_ROLE_SUBSCRIPT`: subíndice.
- 120: `ATSPI_ROLE_SUPERSCRIPT`: superíndice.
- 121: `ATSPI_ROLE_DESCRIPTION_LIST`: lista de descripciones.
- 122: `ATSPI_ROLE_DESCRIPTION_TERM`: término.
- 123: `ATSPI_ROLE_DESCRIPTION_VALUE`: descripción.
- 124: `ATSPI_ROLE_FOOTNOTE`: nota al pie.
- 125: `ATSPI_ROLE_CONTENT_DELETION`: texto eliminado.
- 126: `ATSPI_ROLE_CONTENT_INSERTION`: texto insertado.
- 127: `ATSPI_ROLE_MARK`: resaltado.
- 128: `ATSPI_ROLE_SUGGESTION`: sugerencia.
- 129: `ATSPI_ROLE_PUSH_BUTTON_MENU`: botón con menú.
- 130: `ATSPI_ROLE_SWITCH`: interruptor.
- 43: `ATSPI_ROLE_PUSH_BUTTON`: botón.

## estados

valor, nombre y qué se habla cuando el estado está presente. interno significa que se usa para decidir pero no se dice.

- 0: `ATSPI_STATE_INVALID`: interno.
- 1: `ATSPI_STATE_ACTIVE`: interno.
- 2: `ATSPI_STATE_ARMED`: interno.
- 3: `ATSPI_STATE_BUSY`: ocupado.
- 4: `ATSPI_STATE_CHECKED`: marcado.
- 5: `ATSPI_STATE_COLLAPSED`: contraído.
- 6: `ATSPI_STATE_DEFUNCT`: interno.
- 7: `ATSPI_STATE_EDITABLE`: editable.
- 8: `ATSPI_STATE_ENABLED`: interno.
- 9: `ATSPI_STATE_EXPANDABLE`: interno.
- 10: `ATSPI_STATE_EXPANDED`: expandido.
- 11: `ATSPI_STATE_FOCUSABLE`: interno.
- 12: `ATSPI_STATE_FOCUSED`: interno.
- 13: `ATSPI_STATE_HAS_TOOLTIP`: interno.
- 14: `ATSPI_STATE_HORIZONTAL`: horizontal.
- 15: `ATSPI_STATE_ICONIFIED`: minimizado.
- 16: `ATSPI_STATE_MODAL`: modal.
- 17: `ATSPI_STATE_MULTI_LINE`: varias líneas.
- 18: `ATSPI_STATE_MULTISELECTABLE`: selección múltiple.
- 19: `ATSPI_STATE_OPAQUE`: interno.
- 20: `ATSPI_STATE_PRESSED`: presionado.
- 21: `ATSPI_STATE_RESIZABLE`: interno.
- 22: `ATSPI_STATE_SELECTABLE`: interno.
- 23: `ATSPI_STATE_SELECTED`: seleccionado.
- 24: `ATSPI_STATE_SENSITIVE`: interno.
- 25: `ATSPI_STATE_SHOWING`: interno.
- 26: `ATSPI_STATE_SINGLE_LINE`: interno.
- 27: `ATSPI_STATE_STALE`: interno.
- 28: `ATSPI_STATE_TRANSIENT`: interno.
- 29: `ATSPI_STATE_VERTICAL`: vertical.
- 30: `ATSPI_STATE_VISIBLE`: interno.
- 31: `ATSPI_STATE_MANAGES_DESCENDANTS`: interno.
- 32: `ATSPI_STATE_INDETERMINATE`: parcialmente marcado.
- 33: `ATSPI_STATE_REQUIRED`: obligatorio.
- 34: `ATSPI_STATE_TRUNCATED`: truncado.
- 35: `ATSPI_STATE_ANIMATED`: interno.
- 36: `ATSPI_STATE_INVALID_ENTRY`: valor inválido.
- 37: `ATSPI_STATE_SUPPORTS_AUTOCOMPLETION`: con autocompletado.
- 38: `ATSPI_STATE_SELECTABLE_TEXT`: interno.
- 39: `ATSPI_STATE_IS_DEFAULT`: predeterminado.
- 40: `ATSPI_STATE_VISITED`: visitado.
- 41: `ATSPI_STATE_CHECKABLE`: interno.
- 42: `ATSPI_STATE_HAS_POPUP`: con menú.
- 43: `ATSPI_STATE_READ_ONLY`: solo lectura.
- 39: `ATSPI_STATE_DEFAULT`: predeterminado.

## relaciones

- 0: `ATSPI_RELATION_NULL`: sin relación.
- 1: `ATSPI_RELATION_LABEL_FOR`: es la etiqueta de otro objeto.
- 2: `ATSPI_RELATION_LABELLED_BY`: está etiquetado por otro objeto; es la fuente principal del nombre hablado.
- 3: `ATSPI_RELATION_CONTROLLER_FOR`: controla a otro objeto.
- 4: `ATSPI_RELATION_CONTROLLED_BY`: es controlado por otro objeto.
- 5: `ATSPI_RELATION_MEMBER_OF`: pertenece a un grupo; da 'dos de cinco' en botones de opción.
- 6: `ATSPI_RELATION_TOOLTIP_FOR`: es el mensaje emergente de otro objeto.
- 7: `ATSPI_RELATION_NODE_CHILD_OF`: es hijo en un árbol lógico; da el nivel en árboles.
- 8: `ATSPI_RELATION_NODE_PARENT_OF`: es padre en un árbol lógico.
- 9: `ATSPI_RELATION_EXTENDED`: relación propia de la aplicación.
- 10: `ATSPI_RELATION_FLOWS_TO`: el contenido sigue en otro objeto; lo usa decir todo.
- 11: `ATSPI_RELATION_FLOWS_FROM`: el contenido viene de otro objeto.
- 12: `ATSPI_RELATION_SUBWINDOW_OF`: es subventana de otro objeto.
- 13: `ATSPI_RELATION_EMBEDS`: incrusta a otro objeto; une ventanas con documentos.
- 14: `ATSPI_RELATION_EMBEDDED_BY`: está incrustado en otro objeto.
- 15: `ATSPI_RELATION_POPUP_FOR`: es emergente de otro objeto.
- 16: `ATSPI_RELATION_PARENT_WINDOW_OF`: es ventana padre de otra.
- 17: `ATSPI_RELATION_DESCRIPTION_FOR`: describe a otro objeto.
- 18: `ATSPI_RELATION_DESCRIBED_BY`: está descrito por otro objeto; se habla después del nombre.
- 19: `ATSPI_RELATION_DETAILS`: tiene detalles en otro objeto.
- 20: `ATSPI_RELATION_DETAILS_FOR`: aporta detalles a otro objeto.
- 21: `ATSPI_RELATION_ERROR_MESSAGE`: su mensaje de error está en otro objeto; se habla al quedar inválido.
- 22: `ATSPI_RELATION_ERROR_FOR`: es el mensaje de error de otro objeto.

## `AtspiCoordType`

tipo de coordenadas. `ATSPI_COORD_TYPE_SCREEN` no se puede cumplir en wayland, según `devel-docs/at-spi3.rst`.

- 0: `ATSPI_COORD_TYPE_SCREEN`.
- 1: `ATSPI_COORD_TYPE_WINDOW`.
- 2: `ATSPI_COORD_TYPE_PARENT`.
- 3: `ATSPI_COORD_TYPE_LAST_DEFINED`.

## `AtspiCollectionSortOrder`

orden de resultados de `Collection`.

- 0: `ATSPI_Collection_SORT_ORDER_INVALID`.
- 1: `ATSPI_Collection_SORT_ORDER_CANONICAL`.
- 2: `ATSPI_Collection_SORT_ORDER_FLOW`.
- 3: `ATSPI_Collection_SORT_ORDER_TAB`.
- 4: `ATSPI_Collection_SORT_ORDER_REVERSE_CANONICAL`.
- 5: `ATSPI_Collection_SORT_ORDER_REVERSE_FLOW`.
- 6: `ATSPI_Collection_SORT_ORDER_REVERSE_TAB`.
- 7: `ATSPI_Collection_SORT_ORDER_LAST_DEFINED`.

## `AtspiCollectionMatchType`

tipo de coincidencia de `Collection`.

- 0: `ATSPI_Collection_MATCH_INVALID`.
- 1: `ATSPI_Collection_MATCH_ALL`.
- 2: `ATSPI_Collection_MATCH_ANY`.
- 3: `ATSPI_Collection_MATCH_NONE`.
- 4: `ATSPI_Collection_MATCH_EMPTY`.
- 5: `ATSPI_Collection_MATCH_LAST_DEFINED`.

## `AtspiCollectionTreeTraversalType`

forma de recorrer el árbol en `Collection`.

- 0: `ATSPI_Collection_TREE_RESTRICT_CHILDREN`.
- 1: `ATSPI_Collection_TREE_RESTRICT_SIBLING`.
- 2: `ATSPI_Collection_TREE_INORDER`.
- 3: `ATSPI_Collection_TREE_LAST_DEFINED`.

## `AtspiComponentLayer`

capas de `Component.GetLayer`.

- 0: `ATSPI_LAYER_INVALID`.
- 1: `ATSPI_LAYER_BACKGROUND`.
- 2: `ATSPI_LAYER_CANVAS`.
- 3: `ATSPI_LAYER_WIDGET`.
- 4: `ATSPI_LAYER_MDI`.
- 5: `ATSPI_LAYER_POPUP`.
- 6: `ATSPI_LAYER_OVERLAY`.
- 7: `ATSPI_LAYER_WINDOW`.
- 8: `ATSPI_LAYER_LAST_DEFINED`.

## `AtspiTextBoundaryType`

límites de las llamadas viejas de texto.

- 0: `ATSPI_TEXT_BOUNDARY_CHAR`.
- 1: `ATSPI_TEXT_BOUNDARY_WORD_START`.
- 2: `ATSPI_TEXT_BOUNDARY_WORD_END`.
- 3: `ATSPI_TEXT_BOUNDARY_SENTENCE_START`.
- 4: `ATSPI_TEXT_BOUNDARY_SENTENCE_END`.
- 5: `ATSPI_TEXT_BOUNDARY_LINE_START`.
- 6: `ATSPI_TEXT_BOUNDARY_LINE_END`.
- 7: `ATSPI_TEXT_BOUNDARY_LAST_DEFINED`.

## `AtspiTextGranularity`

unidades de `GetStringAtOffset`.

- 0: `ATSPI_TEXT_GRANULARITY_CHAR`.
- 1: `ATSPI_TEXT_GRANULARITY_WORD`.
- 2: `ATSPI_TEXT_GRANULARITY_SENTENCE`.
- 3: `ATSPI_TEXT_GRANULARITY_LINE`.
- 4: `ATSPI_TEXT_GRANULARITY_PARAGRAPH`.

## `AtspiTextClipType`

recorte de `GetBoundedRanges`.

- 0: `ATSPI_TEXT_CLIP_NONE`.
- 1: `ATSPI_TEXT_CLIP_MIN`.
- 2: `ATSPI_TEXT_CLIP_MAX`.
- 3: `ATSPI_TEXT_CLIP_BOTH`.
- 4: `ATSPI_TEXT_CLIP_LAST_DEFINED`.

## `AtspiKeyEventType`

tipo de evento de tecla.

- 0: `ATSPI_KEY_PRESSED`.
- 1: `ATSPI_KEY_RELEASED`.
- 2: `ATSPI_KEY_EVENT_LAST_DEFINED`.

## `AtspiEventType`

tipo de evento de dispositivo.

- 0: `ATSPI_KEY_PRESSED_EVENT`.
- 1: `ATSPI_KEY_RELEASED_EVENT`.
- 2: `ATSPI_BUTTON_PRESSED_EVENT`.
- 3: `ATSPI_BUTTON_RELEASED_EVENT`.
- 4: `ATSPI_EVENT_LAST_DEFINED`.

## `AtspiKeySynthType`

forma de sintetizar teclas.

- 0: `ATSPI_KEY_PRESS`.
- 1: `ATSPI_KEY_RELEASE`.
- 2: `ATSPI_KEY_PRESSRELEASE`.
- 3: `ATSPI_KEY_SYM`.
- 4: `ATSPI_KEY_STRING`.
- 5: `ATSPI_KEY_LOCKMODIFIERS`.
- 6: `ATSPI_KEY_UNLOCKMODIFIERS`.
- 7: `ATSPI_KEY_SYNTH_LAST_DEFINED`.

## `AtspiModifierType`

modificadores; el valor es la posición del bit.

- 0: `ATSPI_MODIFIER_SHIFT`.
- 1: `ATSPI_MODIFIER_SHIFTLOCK`.
- 2: `ATSPI_MODIFIER_CONTROL`.
- 3: `ATSPI_MODIFIER_ALT`.
- 4: `ATSPI_MODIFIER_META`.
- 5: `ATSPI_MODIFIER_META2`.
- 6: `ATSPI_MODIFIER_META3`.
- 6: `ATSPI_MODIFIER_SUPER`.
- 14: `ATSPI_MODIFIER_NUMLOCK`.

## `AtspiCache`

qué guarda la caché de libatspi.

- 0: `ATSPI_CACHE_NONE`.
- 1: `ATSPI_CACHE_PARENT`.
- 2: `ATSPI_CACHE_CHILDREN`.
- 4: `ATSPI_CACHE_NAME`.
- 8: `ATSPI_CACHE_DESCRIPTION`.
- 16: `ATSPI_CACHE_STATES`.
- 32: `ATSPI_CACHE_ROLE`.
- 64: `ATSPI_CACHE_INTERFACES`.
- 128: `ATSPI_CACHE_ATTRIBUTES`.
- 1073741823: `ATSPI_CACHE_ALL`.
- 127: `ATSPI_CACHE_DEFAULT`.
- 1073741824: `ATSPI_CACHE_UNDEFINED`.

## `AtspiScrollType`

tipo de desplazamiento de `ScrollTo`.

- 0: `ATSPI_SCROLL_TOP_LEFT`.
- 1: `ATSPI_SCROLL_BOTTOM_RIGHT`.
- 2: `ATSPI_SCROLL_TOP_EDGE`.
- 3: `ATSPI_SCROLL_BOTTOM_EDGE`.
- 4: `ATSPI_SCROLL_LEFT_EDGE`.
- 5: `ATSPI_SCROLL_RIGHT_EDGE`.
- 6: `ATSPI_SCROLL_ANYWHERE`.
- 7: `ATSPI_SCROLL_LAST_DEFINED`.

## `AtspiLive`

cortesía de `Object.Announcement` y regiones vivas.

- 0: `ATSPI_LIVE_NONE`.
- 1: `ATSPI_LIVE_POLITE`.
- 2: `ATSPI_LIVE_ASSERTIVE`.

## `AtspiLocaleType`

categoría de `Application.GetLocale`.

- 0: `ATSPI_LOCALE_TYPE_MESSAGES`.
- 1: `ATSPI_LOCALE_TYPE_COLLATE`.
- 2: `ATSPI_LOCALE_TYPE_CTYPE`.
- 3: `ATSPI_LOCALE_TYPE_MONETARY`.
- 4: `ATSPI_LOCALE_TYPE_NUMERIC`.
- 5: `ATSPI_LOCALE_TYPE_TIME`.
- 6: `ATSPI_LOCALE_TYPE_LAST_DEFINED`.

## `AtspiDeviceCapability`

capacidades del dispositivo de libatspi.

- 1: `ATSPI_DEVICE_CAP_KEYBOARD_MONITOR`.
- 2: `ATSPI_DEVICE_CAP_KEYBOARD_SYNTH`.
- 4: `ATSPI_DEVICE_CAP_KEYBOARD_GRAB`.
- 8: `ATSPI_DEVICE_CAP_POINTER_MONITOR`.
- 16: `ATSPI_DEVICE_CAP_POINTER_SYNTH`.
- 32: `ATSPI_DEVICE_CAP_TOUCH_MONITOR`.
- 64: `ATSPI_DEVICE_CAP_TOUCH_SYNTH`.
