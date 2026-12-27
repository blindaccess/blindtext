# referencia 13: audio de baja latencia

fuentes leídas el 2026-11-01 de `pipewire/pipewire` rama master: `src/pipewire/stream.h`, `doc/dox/config/pipewire-props.7.md`, `doc/dox/internals/latency.dox`. también `org.freedesktop.portal.Realtime.xml` de xdg-desktop-portal y `data/dbus-interfaces/org.freedesktop.RealtimeKit1.xml` de mutter.

## camino de salida elegido

1. pipewire nativo, la opción normal en escritorios actuales.
2. alsa directo con mapeo de memoria, cuando no hay pipewire: consola, arranque temprano y recuperación.

no se usa pulseaudio.

## api de flujos de pipewire

funciones de `stream.h`: `pw_stream_new`, `pw_stream_new_simple`, `pw_stream_destroy`, `pw_stream_add_listener`, `pw_stream_connect`, `pw_stream_disconnect`, `pw_stream_get_state`, `pw_stream_get_name`, `pw_stream_get_core`, `pw_stream_get_properties`, `pw_stream_update_properties`, `pw_stream_get_node_id`, `pw_stream_set_error`, `pw_stream_update_params`, `pw_stream_set_param`, `pw_stream_get_control`, `pw_stream_set_control`, `pw_stream_get_time_n`, `pw_stream_get_nsec`, `pw_stream_get_data_loop`, `pw_stream_dequeue_buffer`, `pw_stream_queue_buffer`, `pw_stream_return_buffer`, `pw_stream_set_active`, `pw_stream_flush`, `pw_stream_is_driving`, `pw_stream_is_lazy`, `pw_stream_set_rate`, `pw_stream_trigger_process`, `pw_stream_emit_event`.

banderas de conexión que importan:

- `PW_STREAM_FLAG_AUTOCONNECT`: conecta sola a la salida.
- `PW_STREAM_FLAG_MAP_BUFFERS`: mapea los búferes.
- `PW_STREAM_FLAG_RT_PROCESS`: llama a `process` desde el hilo de tiempo real. dentro de esa función solo se puede usar código seguro para tiempo real: nada de reservar memoria, ni bloquear, ni escribir registros.
- `PW_STREAM_FLAG_EARLY_PROCESS`: llama a `process` apenas haya búfer. solo sirve sin `RT_PROCESS`.
- `PW_STREAM_FLAG_TRIGGER`: el flujo no se agenda solo, hay que llamar a `pw_stream_trigger_process`.
- `PW_STREAM_FLAG_ASYNC`: los búferes no se manejan desde el `process` de tiempo real.
- `PW_STREAM_FLAG_NO_CONVERT`: sin conversión de formato.
- `PW_STREAM_FLAG_EXCLUSIVE`: acceso exclusivo al nodo.

## propiedades de nodo

- `node.latency`: latencia sugerida como fracción, por ejemplo `64/48000`. es una sugerencia y el grafo puede quedar más alto.
- `node.force-quantum`: fuerza el cuanto mientras el nodo esté activo. el último en activarse gana. cero lo quita.
- `node.lock-quantum`: traba el cuanto.
- `node.rate` y `node.force-rate`: frecuencia del grafo.
- `node.always-process`: procesa siempre aunque no esté enlazado.
- `node.pause-on-idle`: pausa en reposo.
- `node.suspend-on-idle`: suspende en reposo.
- `priority.driver`: prioridad para ser el controlador del grafo.
- `session.suspend-timeout-seconds`: tiempo hasta suspender. valor por defecto 3 segundos.
- `resample.quality`: calidad del remuestreo, 4 por defecto.
- `node.latency-offset-msec`: corrección de latencia.
- `api.alsa.period-size`, `api.alsa.headroom`, `api.alsa.disable-batch`: ajustes del nodo de alsa.

## el problema de la primera sílaba

cuando la salida se suspende por silencio, `session.suspend-timeout-seconds` por defecto en 3 segundos, despertarla toma tiempo. el lector pierde o atrasa la primera palabra. es una de las quejas clásicas y arruina cualquier ganancia en síntesis.

la solución es mantener la salida despierta mientras el lector esté activo, enviando silencio, con un ajuste para desactivarlo en batería.

## cuanto y latencia

el cuanto es la cantidad de muestras por ciclo del grafo. a 48 khz, 64 muestras son 1,33 milisegundos y 256 son 5,33 milisegundos. un cuanto chico aumenta el riesgo de cortes y el uso de cpu. como `node.force-quantum` afecta a todo el grafo, el lector no debe forzar un cuanto extremo sin avisar. se mide y se configura según el equipo.

`pw_stream_get_time_n` da la cola y el retardo para medir la latencia real.

## tiempo real

- pipewire corre su hilo de datos con prioridad por su módulo `module-rt`, con rtkit o límites del sistema.
- `org.freedesktop.RealtimeKit1`: servicio d-bus que da prioridad de tiempo real sin privilegios de root. métodos `MakeThreadRealtime`, `MakeThreadRealtimeWithPID`, `MakeThreadHighPriority`, `MakeThreadHighPriorityWithPID`, `ResetKnown`, `ResetAll`, `Exit`; propiedades `RTTimeUSecMax`, `MaxRealtimePriority`, `MinNiceLevel`.
- `org.freedesktop.portal.Realtime`: lo mismo desde sandbox, métodos `MakeThreadRealtimeWithPID` y `MakeThreadHighPriorityWithPID`.
- el hilo de inferencia no debe ser de tiempo real estricto: si se cuelga, tira abajo el sistema. usar prioridad alta acotada.

## cómo cortar la voz al instante

el corte no puede depender de la síntesis. el diseño:

- la síntesis escribe a un anillo sin bloqueos, de un productor y un consumidor.
- cada frase lleva un número de generación.
- la tecla sube un contador atómico.
- la función `process` compara el contador. si cambió, aplica un fundido de 1 a 3 milisegundos para evitar el chasquido y descarta el resto.
- el costo del corte queda en un ciclo del grafo.

## mezcla interna

voz, sonidos del sistema y tonos de progreso se mezclan adentro de blindtext en un solo flujo. así todos comparten el mismo reloj y el corte es uniforme. el paneo estéreo puede indicar posición.

## alsa directo

se usa solo si no hay pipewire. flujo: abrir el pcm, fijar hardware y software, usar mapeo de memoria, y escribir en ciclos cortos. `Documentation/sound/designs/timestamping.rst` describe cómo leer marcas de tiempo.

## bluetooth

los auriculares bluetooth suman latencia que ningún software puede bajar. se detecta el tipo de salida y se informa.
