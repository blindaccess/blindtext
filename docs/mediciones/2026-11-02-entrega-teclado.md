# reservas al retirar teclas entregadas por gnome

- vm201 debian13.7 x86_64, rust1.99.1 depuración, gnome/mutter48.7 wayland headless y bus privado. sonda EE/examples/monitor_eventos.rs con AsignadorContador.
- constructor y protocolo de preparación fuera de la medición. control positivo vec4096 bytes observado por black_box, contador mayor que cero. cada llamada a siguiente_evento durante la espera/retirada medida por separado exige contador0, antes de propagar error o validar campos.
- una pulsación y liberación de keysym97 generadas por RemoteDesktop en la misma sesión privada. resultado0 y entrega comprobada demuestran que se ejercitaron ambas lecturas con evento, no solo cola vacía. valida símbolo/unichar97, press antes de release, código no nulo/igual y estado consistente. no fija keycode38 ni máscaras del hardware.
- alcance: lecturas ejercitadas en el hilo llamador para esta única tecla. no mide asignaciones del callback/hilo bus, Python, Mutter ni bibliotecas c; no demuestra todas las ramas ni ausencia universal de reservas.
- tiempos RPC impresos por el driver son diagnóstico de preparación, no latencia de tecla/corte/voz ni comparación con orca.
- reproducción: compilar cargo build -p pruebas_extremo_a_extremo --example monitor_eventos; exportar BLINDTEXT_SONDA_EVENTOS a su ruta absoluta; ejecutar scripts/pruebas-monitor-teclado.sh --binario scripts/sonda-entrega-teclado.py --salida LOG. solo linux/gnome privado.
- evidencia: docs/revisiones/2026-11-02-entrega-teclado/linux/entrada3-entrega-gnome.log y fuente comparada por hash al cierre de controles.
