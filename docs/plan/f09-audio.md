# f09: audio

objetivo: sacar muestras con la menor latencia estable, y cortar al instante.

crates: `concurrencia`, `infraestructura_audio`, `ffi_pipewire`, `ffi_alsa`, `ffi_linux`, `infraestructura_sistema`.

depende de: f05.

terminado cuando: un tono de prueba sale sin cortes en 24 horas, el corte llega en un ciclo de audio y la voz nueva empieza en ese mismo ciclo, medido.

cantidad de puntos: 41.

## puntos

- f09.001: escribir `ffi_pipewire` con el mínimo de funciones de la referencia 13.
- f09.002: comentar la invariante de cada bloque `unsafe`.
- f09.003: implementar en `concurrencia` el anillo de un productor y un consumidor sin bloqueos.
- f09.004: probar el anillo con `proptest` y con hilos reales.
- f09.005: crear el flujo de salida con `PW_STREAM_FLAG_AUTOCONNECT`, `PW_STREAM_FLAG_MAP_BUFFERS` y `PW_STREAM_FLAG_RT_PROCESS`.
- f09.006: pedir `node.latency` configurable.
- f09.007: declarar categoría, nombre y función de medios para que el sistema muestre `blindtext`.
- f09.008: implementar la función `process` sin reservar memoria, sin bloquear y sin registros.
- f09.009: verificar con una herramienta que esa función no reserva memoria.
- f09.010: implementar el número de generación y el corte.
- f09.011: aplicar un fundido corto al cortar para evitar el chasquido.
- f09.012: implementar la mezcla interna de voz y sonidos.
- f09.013: implementar control de volumen por canal.
- f09.014: implementar paneo estéreo.
- f09.015: mantener la salida despierta mientras el lector esté activo, con `node.always-process`.
- f09.016: medir el consumo de esa salida despierta.
- f09.017: agregar el ajuste para desactivarla en batería.
- f09.018: seguir el dispositivo por defecto y sobrevivir a cambios de salida.
- f09.019: sobrevivir al reinicio de pipewire.
- f09.020: detectar bluetooth y avisar.
- f09.021: leer la latencia real con `pw_stream_get_time_n`.
- f09.022: probar cuantos de 64, 128 y 256 en cada equipo.
- f09.023: decidir si conviene usar `node.force-quantum` y documentar el impacto en todo el grafo.
- f09.024: decidir remuestreo propio a 48 khz contra el de pipewire, midiendo ambos.
- f09.025: escribir un remuestreador con simd si gana.
- f09.026: escribir `ffi_alsa` con pcm en mapeo de memoria.
- f09.027: implementar la salida alsa directa como respaldo.
- f09.028: caer a alsa si pipewire no aparece.
- f09.029: pedir prioridad con rtkit para los hilos de voz y núcleo.
- f09.030: usar el portal `Realtime` si corre en sandbox.
- f09.031: pedir porciones cortas con `sched_setattr` bajo eevdf.
- f09.032: fijar afinidad a núcleos de rendimiento en procesadores híbridos.
- f09.033: evaluar `/dev/cpu_dma_latency` mientras se habla.
- f09.034: probar con carga pesada de cpu que no haya cortes.
- f09.035: crear sonidos del sistema propios y cargarlos a memoria.
- f09.036: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f09.037: Medir la latencia del grafo por dispositivo (cuanto efectivo y demora informada) y elegir `node.latency` con la menor cifra que no produzca ningún corte en diez minutos bajo carga.
- f09.038: Contar cortes de audio y callbacks tardíos con contadores atómicos, visibles en `blindtext diagnostico latencia`. Un corte de audio es un defecto, no un dato estadístico.
- f09.039: Cortar la voz vieja y empezar la nueva en el mismo ciclo de audio, con un fundido cruzado corto y sin ciclo de silencio intermedio; medir del corte a la primera muestra de la voz nueva.
- f09.040: Reemplazar el sondeo de 5 milisegundos con que el productor de voz espera lugar en el anillo por un despertar explícito, o demostrar con medición que el sondeo no agrega cortes ni latencia.
- f09.041: Comprobar al arrancar la política de planificación efectiva del hilo de datos de audio y avisar con voz si el sistema negó el tiempo real, porque sin él no se sostiene el objetivo de un ciclo.
