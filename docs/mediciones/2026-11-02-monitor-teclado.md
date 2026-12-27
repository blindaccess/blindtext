# reservas de lectura preparada del monitor

- entorno: vm201 debian13.7 x86_64, rust1.99.1 depuración, gnome/mutter48.7 headless, bus privado.
- sonda `crates/pruebas_extremo_a_extremo/examples/monitor_pasivo.rs` usa `ffi_linux::AsignadorContador` global; constructor y rpc fuera de la medición.
- control positivo: vec de4096 bytes observado por black_box, contador mayor que cero. una llamada real a `siguiente_evento` preparada y sin inyección: contador igual a cero. las aserciones y el resultado de lectura se comprueban fuera del intervalo; proceso terminó0.
- alcance: hilo llamador en esa única lectura. no mide reservas c, trabajo de otros hilos, callback con entrega de tecla, todas las ramas de error ni latencia. decodificación de mensajes tiene contador independiente ya integrado.
- ejecución y evidencia en `docs/revisiones/2026-11-02-monitor-teclado/linux/`.
