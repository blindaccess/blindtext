# reservas del control de captura total

- vm201/linux x86_64/rust1.99.1, gnome48.7 y gtk4 privados. sonda monitor_total usa contador por hilo de ffi_linux con control positivo vec4096. se cuentan por separado programar_captura_total, atender_control, estado_control y getter de eventos; no hay contadores anidados.
- tres modos aprobados: activar/liberar/cerrar, muerte y desborde. aserciones0reservas en recorridos ejercitados: un grab confirmado, un ungrab confirmado cuando corresponde, eventos a/b y lectura del desbordamiento por consumidor. el bloqueo intencional del consumidor pertenece al arnés; no se mide rendimiento de esa espera.
- apertura/cierre, formateo, salida y traducción de errores de la sonda a box quedan fuera de zona medida. tampoco mide hilo_bus, c/gtk/compositor, otros tamaños ni rutas remotas de error de las pruebas locales. no se afirma latencia ni plazo duro de liberación.
- evidencia: revisiones/2026-11-03-captura-total/total-linux-final.log y total-*-definitivo.log.962 pruebas linux, diez escenarios y289fuentes iguales; controles mac pendientes al preparar integración.
