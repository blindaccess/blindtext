# reservas del corte desde teclado

- fuente: tanda sobre1.01.12, manifiesto296archivos en revisión. linux x86_64, vm201 de3gib, compilación depuración; no constituye banco de latencia.
- prueba reservas_voz: AsignadorContador con control positivo, mide solo hilo llamador alrededor de cortar_por_evento con ControlVoz/ControlAudio reales ya construidos. resultado0reservas. no cuenta trabajador espeak ni recepción d-bus. después se comprueba invalidación del productor de audio/marca previa, silencio del procesador y síntesis de anuncio nuevo.
- ejemplo monitor_corte: control positivo antes del consumo; mide getter siguiente_evento_con_corte por llamada con controles de cuenta Cell preconstruidos. resultado0reservas en vacío y8eventos por cada una de dos políticas. no cuenta hilo_bus ni salida gtk. cualquier pulsación, solo control.
- ni duración de pruebas ni esperas del arnés prueban tiempo de respuesta. una copia pcm concurrente puede devolver un prefijo comenzado antes del corte. no existe todavía backend audible ni corte atómico de dos componentes.
