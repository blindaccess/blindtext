# referencia 14: braille y matemática

fuentes leídas el 2026-11-01: `Programs/brlapi.h.in` de brltty, `liblouis/liblouis.h.in` de liblouis 3.39.0, y repositorio `daisy/MathCAT` versión 0.7.7.

## brltty y brlapi

brltty es el servicio que habla con las líneas braille. brlapi es su protocolo para aplicaciones, por socket. orca lo usa con `python3-brlapi`.

funciones de `brlapi.h`:

- conexión: `brlapi_openConnection`, `brlapi_closeConnection`, `brlapi_getFileDescriptor`, `brlapi_getHandleSize`, `brlapi_setClientData`, `brlapi_getClientData`.
- información: `brlapi_getDriverName`, `brlapi_getModelIdentifier`, `brlapi_getDisplaySize`, `brlapi_getLibraryVersion`.
- tomar control: `brlapi_enterTtyMode`, `brlapi_enterTtyModeWithPath`, `brlapi_leaveTtyMode`, `brlapi_setFocus`.
- escribir: `brlapi_writeText`, `brlapi_writeTextWin`, `brlapi_writeWText`, `brlapi_writeDots`, `brlapi_write`, `brlapi_writeWin`.
- teclas: `brlapi_readKey`, `brlapi_readKeyWithTimeout`, `brlapi_expandKeyCode`, `brlapi_describeKeyCode`, `brlapi_ignoreAllKeys`, `brlapi_acceptAllKeys`, `brlapi_ignoreKeys`, `brlapi_acceptKeys`, `brlapi_ignoreKeyRanges`, `brlapi_acceptKeyRanges`.
- parámetros: `brlapi_getParameter`, `brlapi_getParameterAlloc`, `brlapi_setParameter`, `brlapi_watchParameter`, `brlapi_unwatchParameter`.
- modo crudo: `brlapi_enterRawMode`, `brlapi_leaveRawMode`, `brlapi_sendRaw`, `brlapi_recvRaw`, `brlapi_suspendDriver`, `brlapi_resumeDriver`, `brlapi_pause`, `brlapi_sync`.
- paquetes: `brlapi_readPacket`, `brlapi_readPacketHeader`, `brlapi_readPacketContent`, `brlapi_writePacket`, `brlapi_getPacketTypeName`.
- errores: `brlapi_perror`, `brlapi_strerror`, `brlapi_strexception`, `brlapi_setExceptionHandler`, `brlapi_defaultExceptionHandler`.

`brlapi_getFileDescriptor` permite integrar las teclas de la línea al lazo de eventos, sin hilo extra.

## liblouis

traduce texto a braille con contracción y vuelve de braille a texto. orca lo usa por `python3-louis`.

funciones de `liblouis.h`: `lou_version`, `lou_charSize`, `lou_translateString`, `lou_translate`, `lou_translatePrehyphenated`, `lou_hyphenate`, `lou_dotsToChar`, `lou_charToDots`, `lou_backTranslateString`, `lou_backTranslate`, `lou_compileString`, `lou_getTypeformForEmphClass`, `lou_getEmphClasses`, `lou_freeEmphClasses`, `lou_checkTable`, `lou_getTable`, `lou_findTable`, `lou_findTables`, `lou_getTableInfo`, `lou_listTables`, `lou_indexTables`, `lou_freeTableFile`, `lou_freeTableFiles`, `lou_freeTableInfo`, `lou_registerTableResolver`, `lou_registerLogCallback`, `lou_setLogLevel`, `lou_logFile`, `lou_logPrint`, `lou_logEnd`, `lou_readCharFromFile`, `lou_setDataPath`, `lou_getDataPath`, `lou_getProgramPath`, `lou_free`.

## matemática: mathcat

- mathcat convierte mathml en voz, braille y navegación.
- está escrito en rust, así que entra como dependencia directa.
- orca lo compila con `cargo` a través del subproyecto `mathcat-py`, y su changelog de la 51.rc anota la versión `7.6-rc.3`.
- el último lanzamiento en github es 0.7.7, del 2026-10-21. la numeración difiere de la de orca, hay que confirmarla al integrar.
- el mathml no llega como un atributo: orca lo reconstruye recorriendo el árbol accesible desde la raíz matemática, en `ax_utilities_math.py`, con `find_math_root` y `get_mathml`.

las funciones a portar de orca están en `math_navigator.py`, `math_presenter.py` y `ax_utilities_math.py`.
