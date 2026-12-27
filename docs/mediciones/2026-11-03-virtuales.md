# reservas de modificadores virtuales

- linux x86_64/rust1.99.1, vm201; asignador contador por hilo ffi_linux con control positivo vec4096. prueba reservas_teclado::modificadores_virtuales_conservan_eventos_y_no_reservan_en_las_trayectorias_medidas. entradas preparadas antes de contar; configurar, procesar secuencia de ocho eventos y reiniciar se cuentan en el hilo llamador. alias, repetición con keysym cambiado, release distinto, bit31 y unicode crudo conservados; consulta numérica de mapa explícito/desconocido.
- primera ejecución aprobó0reservas en configuración/procesamiento/reinicio. sonda gnome+gtk mide getter y procesador por separado, sin contadores anidados, y validaciones/salida fuera de zona medida. repetición definitiva aprobada con consulta numérica:954 pruebas, cuatro escenarios y287 fuentes iguales; ver registro final de revisión.
- no se cuentan apertura/cierre del monitor, hilos del lazo, c, gtk o compositor. no se midieron rutas de capacidad/código ausente del procesador; son pruebas funcionales. tiempos del arnés no constituyen medición de latencia ni garantía de planificación.

- cierre1.01.09:954 pruebas linux sin fallos/omisiones, cinco controles/cuatro escenarios/287fuentes; siete controles mac y limpieza final ambas. mapa numérico real de producción sigue pendiente.
