# referencia 15: qué hace orca, para llegar a la paridad

fuente: repositorio `GNOME/orca`, versión 51.2, commit `c91ce17`, del 2026-10-30. el código es lgpl: se lee para entender el comportamiento, y no se copia.

## tamaño

- unas 125.750 líneas de python en `src/orca`, en 215 archivos más los guiones.
- `speech_generator.py`: 4.410 líneas.
- `src/orca/scripts/web/`: unas 6.900 líneas.
- `ax_utilities_role.py`: 2.816 líneas.
- `structural_navigator.py`: 2.408 líneas.
- `braille_generator.py`: 1.902 líneas.
- `caret_navigator.py`: 1.861 líneas.
- `flat_review.py`: 1.398 líneas.

## estructura

- `event_manager.py`: cola con prioridad y descarte de eventos viejos.
- `focus_manager.py`: foco actual.
- `ax_*.py`: envoltorios de at-spi.
- `*_presenter.py` y `*_navigator.py`: funciones.
- `speech_generator.py`, `braille_generator.py`, `sound_generator.py`: qué se presenta por rol.
- `scripts/`: comportamiento por toolkit y aplicación.
- `dbus_service.py`: control remoto `org.gnome.Orca1.Service`, ruta `/org/gnome/Orca1/Service`.
- `output_recorder.py`: graba lo presentado en jsonl. es el oráculo de las pruebas de paridad.
- `gsettings_registry.py`: preferencias.
- `speechdispatcherfactory.py` y `spiel.py`: voz.

## arranque

`orca.service`:

- `Type=notify-reload`, `ExecStart=orca --replace`, `Restart=always`, `WatchdogSec=10`, `Slice=session.slice`.
- `PartOf=graphical-session.target`, `After=graphical-session.target`.
- `Wants=at-spi-dbus-bus.service`, `Wants=speech-dispatcher.socket`.

`orca-autostart.desktop`:

- `Exec=orca --replace`.
- `AutostartCondition=GSettings org.gnome.desktop.a11y.applications screen-reader-enabled`.

## atajos

- modificador en distribución de escritorio: insert.
- modificador en distribución de portátil: bloqueo de mayúsculas.
- preferencias: modificador más barra espaciadora.
- aprendizaje: modificador más `h`.

## eventos que escucha

`document:attributes-changed`, `document:load-complete`, `document:load-stopped`, `document:page-changed`, `document:reload`, `mouse:button`, `object:active-descendant-changed`, `object:announcement`, `object:attributes-changed`, `object:children-changed`, `object:column-reordered`, `object:property-change`, `object:row-reordered`, `object:selection-changed`, `object:state-changed`, `object:text-attributes-changed`, `object:text-caret-moved`, `object:text-changed`, `object:text-selection-changed`, `object:value-changed`, `window:activate`, `window:create`, `window:deactivate`, `window:destroy`.

## prioridad de eventos

- máxima: `window:*`, `object:state-changed:active` en ventana o diálogo, anuncios asertivos y texto en regiones vivas asertivas.
- más alta: menú expandido en el foco.
- alta: `object:state-changed:focused`, `object:active-descendant-changed`, anuncios corteses.
- media alta: texto cambiado en general.
- media: `object:text-selection-changed`.
- normal: el resto.
- más baja: `object:state-changed:invalid-entry` y cambio de descripción.
- baja: `object:children-changed`.

## comandos

151 comandos con nombre propio más los que arma la navegación estructural.

### acciones

archivo `action_presenter_command_definitions.py`.

- `show_actions_list`: mostrar la lista de acciones del objeto.

### braille

archivo `braille_presenter_command_definitions.py`.

- `panBrailleLeftHandler`: desplazar la línea braille a la izquierda.
- `panBrailleRightHandler`: desplazar la línea braille a la derecha.
- `contractedBrailleHandler`: alternar braille contraído.
- `toggle_braille_monitor`: alternar el monitor braille.

### navegación con cursor

archivo `caret_navigator_command_definitions.py`.

- `toggle_enabled`: alternar la navegación con cursor.
- `next_character`: ir al carácter siguiente.
- `previous_character`: ir al carácter anterior.
- `next_word`: ir a la palabra siguiente.
- `previous_word`: ir a la palabra anterior.
- `next_line`: ir a la línea siguiente.
- `previous_line`: ir a la línea anterior.
- `start_of_file`: ir al inicio del documento.
- `end_of_file`: ir al final del documento.
- `start_of_line`: ir al inicio de la línea.
- `end_of_line`: ir al final de la línea.
- `toggle_layout_mode`: alternar el modo de diseño.
- `select_next_character`: seleccionar el carácter siguiente.
- `select_previous_character`: seleccionar el carácter anterior.
- `select_next_word`: seleccionar la palabra siguiente.
- `select_previous_word`: seleccionar la palabra anterior.
- `select_next_line`: seleccionar la línea siguiente.
- `select_previous_line`: seleccionar la línea anterior.
- `select_start_of_file`: seleccionar hasta el inicio del documento.
- `select_end_of_file`: seleccionar hasta el final del documento.
- `select_start_of_line`: seleccionar hasta el inicio de la línea.
- `select_end_of_line`: seleccionar hasta el final de la línea.

### chat

archivo `chat_presenter_command_definitions.py`.

- `chat_toggle_room_name_prefix`: alternar el nombre de sala antes de cada mensaje.
- `chat_toggle_buddy_typing`: alternar el aviso de que alguien escribe.
- `chat_toggle_message_histories`: alternar historiales por sala.
- `chat_previous_message`: leer el mensaje de chat anterior.
- `chat_next_message`: leer el mensaje de chat siguiente.

### portapapeles

archivo `clipboard_command_definitions.py`.

- `present_clipboard_contents`: leer el contenido del portapapeles.

### gestor de comandos

archivo `command_manager_command_definitions.py`.

- `toggle_keyboard_layout`: alternar distribución de escritorio y de portátil.

### depuración

archivo `debugging_tools_manager_command_definitions.py`.

- `cycleDebugLevelHandler`: cambiar el nivel de depuración.
- `clear_atspi_app_cache`: vaciar la caché de la aplicación.

### documentos

archivo `document_presenter_command_definitions.py`.

- `toggle_presentation_mode`: alternar modo navegación y modo foco.
- `enable_sticky_focus_mode`: fijar el modo foco.
- `enable_sticky_browse_mode`: fijar el modo navegación.

### búsqueda

archivo `flat_review_finder_command_definitions.py`.

- `findHandler`: abrir la búsqueda.
- `findNextHandler`: buscar siguiente.
- `findPreviousHandler`: buscar anterior.

### revisión plana

archivo `flat_review_presenter_command_definitions.py`.

- `toggleFlatReviewModeHandler`: alternar la revisión plana.
- `reviewHomeHandler`: revisión: ir arriba a la izquierda.
- `reviewEndHandler`: revisión: ir abajo a la derecha.
- `reviewBottomLeftHandler`: revisión: ir abajo a la izquierda.
- `reviewPreviousLineHandler`: revisión: línea anterior.
- `reviewCurrentLineHandler`: revisión: leer línea actual.
- `reviewNextLineHandler`: revisión: línea siguiente.
- `reviewSpellCurrentLineHandler`: revisión: deletrear la línea.
- `reviewPhoneticCurrentLineHandler`: revisión: deletrear la línea con alfabeto fonético.
- `reviewEndOfLineHandler`: revisión: ir al final de la línea.
- `reviewPreviousItemHandler`: revisión: palabra anterior.
- `reviewCurrentItemHandler`: revisión: leer palabra actual.
- `reviewNextItemHandler`: revisión: palabra siguiente.
- `reviewSpellCurrentItemHandler`: revisión: deletrear la palabra.
- `reviewPhoneticCurrentItemHandler`: revisión: deletrear la palabra con alfabeto fonético.
- `reviewPreviousCharacterHandler`: revisión: carácter anterior.
- `reviewCurrentCharacterHandler`: revisión: leer carácter actual.
- `reviewSpellCurrentCharacterHandler`: revisión: leer el carácter con alfabeto fonético.
- `reviewUnicodeCurrentCharacterHandler`: revisión: decir el valor unicode del carácter.
- `reviewNextCharacterHandler`: revisión: carácter siguiente.
- `reviewCurrentAccessibleHandler`: revisión: leer el objeto actual.
- `reviewAboveHandler`: revisión: objeto de arriba.
- `reviewBelowHandler`: revisión: objeto de abajo.
- `showContentsHandler`: revisión: mostrar el contenido completo.
- `flatReviewCopyHandler`: revisión: copiar lo revisado.
- `flatReviewAppendHandler`: revisión: anexar lo revisado al portapapeles.
- `flatReviewSayAllHandler`: revisión: decir todo desde la posición.
- `flatReviewToggleRestrictHandler`: revisión: limitar al objeto actual.
- `move_review_to_focus`: llevar la revisión al foco.
- `move_focus_to_review`: llevar el foco a la revisión.

### modo aprendizaje

archivo `learn_mode_presenter_command_definitions.py`.

- `enterLearnModeHandler`: entrar al modo aprendizaje.

### regiones vivas

archivo `live_region_presenter_command_definitions.py`.

- `toggle_live_region_support`: alternar regiones vivas.
- `present_previous_live_region_message`: leer el mensaje vivo anterior.
- `advance_live_politeness`: cambiar la cortesía de la región actual.
- `toggle_live_region_presentation`: silenciar regiones vivas.
- `present_next_live_region_message`: leer el mensaje vivo siguiente.

### matemática

archivo `math_navigator_command_definitions.py`.

- `math_enter`: entrar a la navegación matemática.

### mouse

archivo `mouse_presenter_command_definitions.py`.

- `toggleMouseReviewHandler`: alternar revisión con mouse.
- `routePointerToItemHandler`: llevar el puntero al objeto actual.
- `leftClickReviewItemHandler`: clic izquierdo en el objeto actual.
- `rightClickReviewItemHandler`: clic derecho en el objeto actual.

### notificaciones

archivo `notification_presenter_command_definitions.py`.

- `present_last_notification`: leer la última notificación.
- `present_next_notification`: leer la notificación siguiente.
- `present_previous_notification`: leer la notificación anterior.
- `show_notification_list`: mostrar la lista de notificaciones.

### navegador de objetos

archivo `object_navigator_command_definitions.py`.

- `object_navigator_up`: navegador de objetos: subir al padre.
- `object_navigator_down`: navegador de objetos: bajar al primer hijo.
- `object_navigator_next`: navegador de objetos: hermano siguiente.
- `object_navigator_previous`: navegador de objetos: hermano anterior.
- `object_navigator_perform_action`: navegador de objetos: activar.
- `object_navigator_toggle_simplify`: navegador de objetos: alternar árbol simplificado.

### perfiles

archivo `profile_manager_command_definitions.py`.

- `cycleSettingsProfileHandler`: cambiar de perfil.
- `presentCurrentProfileHandler`: decir el perfil actual.

### decir todo

archivo `say_all_presenter_command_definitions.py`.

- `sayAllHandler`: decir todo.

### gestión del lector

archivo `screen_reader_manager_command_definitions.py`.

- `shutdownHandler`: salir del lector.
- `preferencesSettingsHandler`: abrir preferencias.
- `appPreferencesSettingsHandler`: abrir preferencias de la aplicación.

### voz

archivo `speech_manager_command_definitions.py`.

- `cycleCapitalizationStyleHandler`: cambiar el estilo de mayúsculas.
- `cycleSpeakingPunctuationLevelHandler`: cambiar el nivel de puntuación.
- `cycleSynthesizerHandler`: cambiar de motor de voz.
- `cycleVoiceSetHandler`: cambiar de conjunto de voces.
- `toggleSilenceSpeechHandler`: silenciar la voz.
- `decreaseSpeechRateHandler`: bajar la velocidad.
- `increaseSpeechRateHandler`: subir la velocidad.
- `decreaseSpeechPitchHandler`: bajar el tono.
- `increaseSpeechPitchHandler`: subir el tono.
- `decreaseSpeechInflectionHandler`: bajar la inflexión.
- `increaseSpeechInflectionHandler`: subir la inflexión.
- `decreaseSpeechVolumeHandler`: bajar el volumen.
- `increaseSpeechVolumeHandler`: subir el volumen.

### presentación de voz

archivo `speech_presenter_command_definitions.py`.

- `changeNumberStyleHandler`: cambiar la lectura de números.
- `toggleSpeechVerbosityHandler`: alternar verbosidad breve y detallada.
- `toggleSpeakingIndentationHandler`: alternar lectura de sangría.
- `toggleTableCellReadModeHandler`: alternar leer celda o fila.
- `toggle_speech_monitor`: alternar el monitor de voz.
- `cycle_text_attribute_change_mode`: cambiar cómo se anuncian atributos de texto.

### navegación estructural

archivo `structural_navigator_command_definitions.py`.

- `structural_navigator_mode_cycle`: cambiar el modo de navegación estructural.

### información del sistema

archivo `system_information_presenter_command_definitions.py`.

- `presentTimeHandler`: decir la hora.
- `presentDateHandler`: decir la fecha.
- `present_battery_status`: decir el estado de la batería.
- `present_cpu_and_memory_usage`: decir uso de cpu y memoria.
- `present_modifier_keys_state`: decir el estado de los modificadores.

### navegación de tablas

archivo `table_navigator_command_definitions.py`.

- `table_navigator_toggle_enabled`: alternar la navegación de tablas.
- `table_cell_left`: celda de la izquierda.
- `table_cell_right`: celda de la derecha.
- `table_cell_up`: celda de arriba.
- `table_cell_down`: celda de abajo.
- `table_cell_first`: primera celda de la tabla.
- `table_cell_last`: última celda de la tabla.
- `table_cell_beginning_of_row`: inicio de la fila.
- `table_cell_end_of_row`: final de la fila.
- `table_cell_top_of_column`: arriba de la columna.
- `table_cell_bottom_of_column`: abajo de la columna.
- `set_dynamic_column_headers_row`: fijar fila de encabezados.
- `clear_dynamic_column_headers_row`: quitar fila de encabezados.
- `set_dynamic_row_headers_column`: fijar columna de encabezados.
- `clear_dynamic_row_headers_column`: quitar columna de encabezados.

### eco de escritura

archivo `typing_echo_presenter_command_definitions.py`.

- `cycleKeyEchoHandler`: cambiar el eco de teclas.

### dónde estoy

archivo `where_am_i_presenter_command_definitions.py`.

- `readCharAttributesHandler`: leer atributos del carácter.
- `show_character_attributes`: mostrar atributos del carácter.
- `presentSizeAndPositionHandler`: decir tamaño y posición.
- `getTitleHandler`: leer el título.
- `getStatusBarHandler`: leer la barra de estado.
- `present_default_button`: leer el botón por defecto.
- `present_cell_formula`: leer la fórmula de la celda.
- `whereAmIBasicHandler`: dónde estoy básico.
- `whereAmIDetailedHandler`: dónde estoy detallado.
- `whereAmILinkHandler`: leer el enlace actual.
- `whereAmISelectionHandler`: leer la selección actual.

### navegación estructural

tecla sola: siguiente. mayúscula más tecla: anterior. mayúscula más alt más tecla: lista.

- `q`: cita, `blockquote`.
- `b`: botón, `button`.
- `x`: casilla de verificación, `checkbox`.
- `c`: cuadro combinado, `combobox`.
- `e`: campo de texto, `entry`.
- `f`: campo de formulario, `form_field`.
- `h`: título, `heading`.
- `g`: imagen, `image`.
- `m`: punto de referencia, `landmark`.
- `l`: lista, `list`.
- `i`: elemento de lista, `list_item`.
- `p`: párrafo, `paragraph`.
- `r`: botón de opción, `radio_button`.
- `t`: tabla, `table`.
- `k`: enlace, `link`.
- `u`: enlace no visitado, `unvisited_link`.
- `v`: enlace visitado, `visited_link`.
- `o`: objeto grande, `large_object`.
- `a`: elemento clicable, `clickable`.

## preferencias

172 claves en `docs/gsettings-schemas.md`.


### `org.gnome.Orca.Braille`

- `braille-progress-bar-updates`, tipo b, por defecto false.
- `computer-braille-at-cursor`, tipo b, por defecto true.
- `contracted-braille`, tipo b, por defecto false.
- `contraction-table`, tipo s, por defecto ''.
- `display-ancestors`, tipo b, por defecto true.
- `enabled`, tipo b, por defecto true.
- `end-of-line-indicator`, tipo b, por defecto true.
- `flash-message-duration`, tipo i, por defecto 5000.
- `flash-messages`, tipo b, por defecto true.
- `flash-messages-detailed`, tipo b, por defecto true.
- `flash-messages-persistent`, tipo b, por defecto false.
- `link-indicator`, tipo enum BrailleIndicator, por defecto 'dots78'.
- `monitor-background`, tipo s, por defecto '#ffffff'.
- `monitor-cell-count`, tipo i, por defecto 32.
- `monitor-foreground`, tipo s, por defecto '#000000'.
- `monitor-show-dots`, tipo b, por defecto false.
- `present-mnemonics`, tipo b, por defecto true.
- `progress-bar-braille-interval`, tipo i, por defecto 10.
- `progress-bar-braille-verbosity`, tipo enum ProgressBarVerbosity, por defecto 'application'.
- `rolename-style`, tipo enum VerbosityLevel, por defecto 'verbose'.
- `selector-indicator`, tipo enum BrailleIndicator, por defecto 'dots78'.
- `text-attributes-indicator`, tipo enum BrailleIndicator, por defecto 'none'.
- `verbosity-level`, tipo enum VerbosityLevel, por defecto 'verbose'.
- `word-wrap`, tipo b, por defecto false.

### `org.gnome.Orca.CaretNavigation`

- `enabled`, tipo b, por defecto true.
- `layout-mode`, tipo b, por defecto true.
- `triggers-focus-mode`, tipo b, por defecto false.

### `org.gnome.Orca.Chat`

- `announce-buddy-typing`, tipo b, por defecto false.
- `message-verbosity`, tipo enum ChatMessageVerbosity, por defecto 'all'.
- `room-histories`, tipo b, por defecto false.
- `speak-room-name`, tipo b, por defecto false.
- `speak-room-name-last`, tipo b, por defecto false.

### `org.gnome.Orca.Document`

- `auto-sticky-focus-mode`, tipo b, por defecto true.
- `find-results-minimum-length`, tipo i, por defecto 4.
- `find-results-verbosity`, tipo enum FindResultsVerbosity, por defecto 'all'.
- `native-nav-triggers-focus-mode`, tipo b, por defecto true.
- `page-summary-on-load`, tipo b, por defecto true.
- `say-all-on-load`, tipo b, por defecto true.

### `org.gnome.Orca.Extensions`

- `approved-user-extensions`, tipo a{ss}, por defecto @a{ss} {}.
- `disabled-extensions`, tipo as, por defecto @as [].
- `settings`, tipo a{sv}, por defecto @a{sv} {}.

### `org.gnome.Orca.FlatReview`

- `display-updates`, tipo b, por defecto true.
- `focus-tracking`, tipo enum FocusTracking, por defecto 'auto'.
- `restricted`, tipo b, por defecto false.
- `speak-updates`, tipo b, por defecto false.

### `org.gnome.Orca.Keybindings`

- `desktop-modifier-keys`, tipo as, por defecto ['Insert', 'KP_Insert'].
- `entries`, tipo a{saas}, por defecto @a{saas} {}.
- `keyboard-layout`, tipo enum KeyboardLayout, por defecto 'desktop'.
- `laptop-modifier-keys`, tipo as, por defecto ['Caps_Lock', 'Shift_Lock'].

### `org.gnome.Orca.LiveRegions`

- `enabled`, tipo b, por defecto true.
- `present-from-inactive-tab`, tipo b, por defecto false.

### `org.gnome.Orca.MathPresentation`

- `auto-zoom-out`, tipo b, por defecto false.
- `braille-code`, tipo s, por defecto 'Nemeth'.
- `braille-nav-highlight`, tipo enum MathBrailleNavHighlight, por defecto 'off'.
- `copy-format`, tipo enum MathCopyFormat, por defecto 'mathml'.
- `language`, tipo s, por defecto 'Auto'.
- `nav-mode`, tipo enum MathNavMode, por defecto 'enhanced'.
- `speech-style`, tipo s, por defecto 'ClearSpeak'.
- `verbosity`, tipo s, por defecto 'Medium'.

### `org.gnome.Orca.MouseReview`

- `enabled`, tipo b, por defecto false.
- `present-tooltips`, tipo b, por defecto false.

### `org.gnome.Orca.ProfileMetadata`

- `display-name`, tipo s, por defecto ''.
- `internal-name`, tipo s, por defecto ''.

### `org.gnome.Orca.Pronunciations`

- `entries`, tipo a{ss}, por defecto @a{ss} {}.

### `org.gnome.Orca.SayAll`

- `announce-article`, tipo b, por defecto true.
- `announce-blockquote`, tipo b, por defecto true.
- `announce-code-block`, tipo b, por defecto true.
- `announce-document`, tipo b, por defecto true.
- `announce-form`, tipo b, por defecto true.
- `announce-grouping`, tipo b, por defecto true.
- `announce-landmark`, tipo b, por defecto true.
- `announce-list`, tipo b, por defecto true.
- `announce-table`, tipo b, por defecto true.
- `announce-tracked-changes`, tipo b, por defecto true.
- `only-speak-displayed-text`, tipo b, por defecto false.
- `rewind-and-fast-forward`, tipo b, por defecto false.
- `structural-navigation`, tipo b, por defecto false.
- `style`, tipo enum SayAllStyle, por defecto 'sentence'.
- `text-attribute-change-mode`, tipo enum TextAttributeChangeMode, por defecto 'off'.

### `org.gnome.Orca.SleepMode`

- `apps`, tipo as, por defecto @as [].

### `org.gnome.Orca.Sound`

- `beep-progress-bar-updates`, tipo b, por defecto false.
- `enabled`, tipo b, por defecto true.
- `progress-bar-beep-interval`, tipo i, por defecto 0.
- `progress-bar-beep-verbosity`, tipo enum ProgressBarVerbosity, por defecto 'application'.
- `volume`, tipo d, por defecto 0.5.

### `org.gnome.Orca.Speech`

- `always-announce-selected-range-in-spreadsheet`, tipo b, por defecto false.
- `announce-article`, tipo b, por defecto true.
- `announce-blockquote`, tipo b, por defecto true.
- `announce-cell-coordinates`, tipo b, por defecto true.
- `announce-cell-headers`, tipo b, por defecto true.
- `announce-cell-span`, tipo b, por defecto true.
- `announce-code-block`, tipo b, por defecto true.
- `announce-document`, tipo b, por defecto true.
- `announce-form`, tipo b, por defecto true.
- `announce-grouping`, tipo b, por defecto true.
- `announce-landmark`, tipo b, por defecto true.
- `announce-list`, tipo b, por defecto true.
- `announce-spreadsheet-cell-coordinates`, tipo b, por defecto true.
- `announce-table`, tipo b, por defecto true.
- `announce-tracked-changes`, tipo b, por defecto true.
- `auto-language-switching`, tipo b, por defecto true.
- `auto-language-switching-ui`, tipo b, por defecto false.
- `capitalization-style`, tipo enum CapitalizationStyle, por defecto 'none'.
- `enable`, tipo b, por defecto true.
- `insert-pauses-between-utterances`, tipo b, por defecto true.
- `messages-are-detailed`, tipo b, por defecto true.
- `monitor-background`, tipo s, por defecto '#000000'.
- `monitor-font-size`, tipo i, por defecto 14.
- `monitor-foreground`, tipo s, por defecto '#ffffff'.
- `only-speak-displayed-text`, tipo b, por defecto false.
- `only-switch-configured-languages`, tipo b, por defecto false.
- `progress-bar-speech-interval`, tipo i, por defecto 10.
- `progress-bar-speech-verbosity`, tipo enum ProgressBarVerbosity, por defecto 'application'.
- `punctuation-level`, tipo enum PunctuationStyle, por defecto 'most'.
- `repeated-character-limit`, tipo i, por defecto 4.
- `speak-blank-lines`, tipo b, por defecto true.
- `speak-description`, tipo b, por defecto true.
- `speak-indentation`, tipo b, por defecto false.
- `speak-indentation-only-if-changed`, tipo b, por defecto false.
- `speak-misspelled-indicator`, tipo b, por defecto true.
- `speak-numbers-as-digits`, tipo b, por defecto false.
- `speak-position-in-set`, tipo b, por defecto false.
- `speak-progress-bar-updates`, tipo b, por defecto true.
- `speak-row-in-document-table`, tipo b, por defecto true.
- `speak-row-in-gui-table`, tipo b, por defecto true.
- `speak-row-in-spreadsheet`, tipo b, por defecto false.
- `speak-text-attribute-changes`, tipo enum TextAttributeChangeMode, por defecto 'off'.
- `speak-tutorial-messages`, tipo b, por defecto true.
- `speak-widget-mnemonic`, tipo b, por defecto true.
- `speech-server`, tipo s, por defecto ''.
- `speech-server-factory`, tipo s, por defecto 'speechdispatcherfactory'.
- `synthesizer`, tipo s, por defecto ''.
- `use-color-names`, tipo b, por defecto true.
- `use-pronunciation-dictionary`, tipo b, por defecto true.
- `verbosity-level`, tipo enum VerbosityLevel, por defecto 'verbose'.

### `org.gnome.Orca.Spellcheck`

- `present-context`, tipo b, por defecto true.
- `spell-error`, tipo b, por defecto true.
- `spell-suggestion`, tipo b, por defecto true.

### `org.gnome.Orca.StructuralNavigation`

- `enabled`, tipo b, por defecto true.
- `large-object-text-length`, tipo i, por defecto 75.
- `skip-unlabeled-images`, tipo b, por defecto false.
- `triggers-focus-mode`, tipo b, por defecto false.
- `wraps`, tipo b, por defecto true.

### `org.gnome.Orca.SystemInformation`

- `date-format`, tipo s, por defecto '%x'.
- `time-format`, tipo s, por defecto '%X'.

### `org.gnome.Orca.TableNavigation`

- `enabled`, tipo b, por defecto true.
- `skip-blank-cells`, tipo b, por defecto false.

### `org.gnome.Orca.TextAttributes`

- `attributes-to-braille`, tipo as, por defecto @as [].
- `attributes-to-speak`, tipo as, por defecto @as [].

### `org.gnome.Orca.TypingEcho`

- `action-keys`, tipo b, por defecto true.
- `alphabetic-keys`, tipo b, por defecto true.
- `character-echo`, tipo b, por defecto false.
- `diacritical-keys`, tipo b, por defecto false.
- `function-keys`, tipo b, por defecto true.
- `key-echo`, tipo b, por defecto true.
- `modifier-keys`, tipo b, por defecto true.
- `navigation-keys`, tipo b, por defecto false.
- `numeric-keys`, tipo b, por defecto true.
- `punctuation-keys`, tipo b, por defecto true.
- `sentence-echo`, tipo b, por defecto false.
- `space`, tipo b, por defecto true.
- `word-echo`, tipo b, por defecto false.

### `org.gnome.Orca.Voice`

- `established`, tipo b, por defecto false.
- `family-dialect`, tipo s, por defecto ''.
- `family-gender`, tipo s, por defecto ''.
- `family-lang`, tipo s, por defecto ''.
- `family-name`, tipo s, por defecto ''.
- `family-variant`, tipo s, por defecto ''.
- `pitch`, tipo d, por defecto 5.0.
- `pitch-range`, tipo d, por defecto 5.0.
- `rate`, tipo i, por defecto 50.
- `volume`, tipo d, por defecto 10.0.

## funciones documentadas

páginas de `help_ng/`.

- `features_actions`: acciones del objeto.
- `features_braille_display_settings`: ajustes de la línea braille.
- `features_braille_flash_messages`: mensajes breves en braille.
- `features_braille_guide`: guía general de braille.
- `features_braille_on_screen_display`: monitor braille en pantalla.
- `features_braille_output`: salida braille.
- `features_braille_progress_bars`: barras de progreso en braille.
- `features_braille_verbosity`: verbosidad braille.
- `features_bypass_mode`: modo paso directo.
- `features_chat`: chat.
- `features_clipboard`: portapapeles.
- `features_debugging`: depuración.
- `features_keyboard_layout`: distribución de teclado.
- `features_learn_mode`: modo aprendizaje.
- `features_math_navigation`: navegación matemática.
- `features_notifications`: notificaciones.
- `features_profiles`: perfiles.
- `features_reading_documents_browse_mode_and_focus_mode`: modo navegación y modo foco.
- `features_reading_documents_caret_navigation`: navegación con cursor.
- `features_reading_documents_live_regions`: regiones vivas.
- `features_reading_documents_native_navigation`: navegación nativa.
- `features_reading_documents_structural_navigation`: navegación estructural.
- `features_reading_documents_table_navigation`: navegación de tablas.
- `features_reviewing_objects_flat_review`: revisión plana.
- `features_reviewing_objects_mouse_review`: revisión con mouse.
- `features_reviewing_objects_object_navigation`: navegador de objetos.
- `features_reviewing_objects_orca_find`: búsqueda.
- `features_say_all`: decir todo.
- `features_settings_backup`: respaldo de ajustes.
- `features_sleep_mode`: modo dormido.
- `features_sound`: sonidos.
- `features_speech_and_voices_container_announcements`: anuncios de contenedores.
- `features_speech_and_voices_global_voice_settings`: ajustes globales de voz.
- `features_speech_and_voices_guide`: guía general de voz.
- `features_speech_and_voices_language_switching`: cambio de idioma.
- `features_speech_and_voices_on_screen_display`: monitor de voz en pantalla.
- `features_speech_and_voices_output`: salida de voz.
- `features_speech_and_voices_progress_bars`: barras de progreso por voz.
- `features_speech_and_voices_pronunciation_dictionary`: diccionario de pronunciación.
- `features_speech_and_voices_tables`: lectura de tablas.
- `features_speech_and_voices_verbosity`: verbosidad.
- `features_speech_and_voices_voice_sets`: conjuntos de voces.
- `features_spell_check`: ortografía.
- `features_system_information`: información del sistema.
- `features_text_attributes`: atributos de texto.
- `features_typing_echo`: eco de escritura.
- `features_user_extensions`: extensiones del usuario.
- `features_where_am_i`: dónde estoy.
