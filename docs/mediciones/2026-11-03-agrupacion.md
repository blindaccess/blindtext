# reservas del control de atajos

- sonda monitor_agrupacion, linux x86_64, rust1.99.1, vm201/gnome48.7 y gtk4 descartables. primera aceptación guardada en registro; repetición definitiva aprobada en el registro final de esta tanda.
- asignador contador por hilo de ffi_linux, control positivo vec4096 antes de empezar. se mide cada llamada a programar_atajos, atender_atajos, estado_atajos y siguiente_evento de la sonda. apertura/cierre, formateo, salida, validaciones y conversión de errores de la sonda a box quedan fuera del contador.
- las aserciones pasaron con cero reservas del asignador rust del hilo llamador en los recorridos ejercitados: reemplazos a/c/b dentro de la ventana, rechazo de cada lista257 y de expansión256 excesiva, envío, lectura de respuestas por getter y16actualizaciones adicionales c/b (17envíos y confirmaciones totales). no mide reservas del hilo_bus, ffi/c, gnome ni gtk.
- tiempo suministrado en el borde9ms comprueba que no se envía antes de10ms; la espera real del arnés permite que venza la ventana antes de servirla. esto verifica la regla de agrupación, no mide latencia ni prueba que se sirva exactamente al vencer bajo carga. se requiere despertar/servir control por resultados y vencimiento pendiente.
- errores remotos, respuesta inválida y plazo se prueban por separado con transporte local; estas rutas no se midieron con contador en esa prueba. no extender la afirmación de reservas a esos fallos ni a cualquier tamaño arbitrario.

- verificación definitiva:947 pruebas sin fallos/omisiones, ocho escenarios y285fuentes iguales. registro final. el filtro de remitente se validó funcionalmente; su ruta de fallo no se añadió al alcance del contador.

- integrado1.01.08; controles y limpieza de ambas máquinas terminados. el estado del proyecto conserva por separado las tres omisiones mac de plataforma y las947 pruebas linux sin omisiones.
