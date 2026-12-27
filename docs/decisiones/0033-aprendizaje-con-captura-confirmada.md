# 0033: aprendizaje con captura confirmada

Fecha: 2026-11-14. Escala: funcionalidad sobre los contratos de teclado y voz existentes.

El modo de una tabla de atajos no garantiza que el compositor capture el teclado. La sesión de aprendizaje posee el monitor y el procesador; solo se activa después de confirmar GrabKeyboard. Conserva el modo de origen para describir qué comando solicitaría cada asociación y nunca entrega una orden para ejecutarlo, tampoco durante entrada o salida.

Se siguen códigos de pulsaciones desde un reposo inicial conocido. Una cola vacía no acredita reposo físico. Solo las pulsaciones nuevas producen descripción; repeticiones y liberaciones conservan seguimiento. Escape solicita salida incluso con modificadores. Se espera la liberación de todas las presiones observadas antes de programar UngrabKeyboard, y Normal exige confirmación. Los atajos específicos permanecen instalados. Una nueva presión durante la RPC puede cruzar la transición: no hay frontera física ni retorno atómico al despachador normal. Esta sesión no implementa paso directo exacto.

El control renueva cada segundo y debe atender el plazo publicado; si deja de hacerlo, la guardia autónoma del monitor cierra la conexión. El constructor y la solicitud de salida consultan errores reales del monitor: su getter de control no demuestra una conexión sana. Al fallar se conservan causa, errores de cierre y los dos resultados del corte; se reinicia el seguimiento y se cierra la sesión.

Aplicación prepara la descripción completa en espacio prestado antes de iniciar voz. No repite el corte efectuado en entrada ni ejecuta la acción descrita. Rechaza idioma sin catálogo, nombre vacío/con controles/excesivo, capacidad insuficiente y rechazo del motor. El catálogo declara los comandos y elementos como tablas que generan correspondencias exhaustivas; añadir una variante sin descripción falla al compilar. La lógica parametrizada sigue en funciones pequeñas. Es la excepción ya declarada del estándar para tablas/catálogos y código generado, sin nueva entrada de deuda ni relajación de compuertas.

La comprobación nativa usa GNOME privado, eventos de RemoteDesktop y GTK como testigo; la voz real pasa por el anillo y el procesador de audio manual. No equivale a PipeWire, sonido físico ni lector final compuesto. Pruebas y resultados están en `docs/revisiones/2026-11-14-aprendizaje-senales`. La tabla/configuración productiva y los cambios de modo sin pérdida continúan abiertos por separado.

Revertir: retirar el coordinador, su caso de presentación y el catálogo sin cambiar el monitor base ni los puertos de voz. No hay configuración de escritorio o dispositivo físico activada por este cambio.
