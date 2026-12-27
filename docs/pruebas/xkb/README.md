# Contraste XKB con Wayland privado

Sondas propias, no partes del lector. Requieren libwayland-client-dev, pkg-config, cc, GTK3/GI y GNOME; no instalan paquetes ni capturan hardware.

Compilar sonda-mapa-wayland.c con cc -std=c11 -Wall -Wextra -Werror y los flags de pkg-config wayland-client. Colocar ejecutable, contrastar-wayland.py y la herramienta oficial key_event_test.py (descargada fuera de Git) en un directorio propio. La herramienta upstream se fija en revisión Orca1acf6f7bf86e13df39dd706b77499cff81f46fa0, SHA2562a244b8098b7b3565174371f5af9649ba9a6122967b097debf175b06c9a1a770. No se copia su implementación LGPL.

Construir cargo build -p pruebas_extremo_a_extremo --example xkb_real. Exportar BLINDTEXT_BINARIO_XKB con ruta absoluta del ejecutable; lanzar scripts/pruebas-monitor-teclado.sh --binario RUTA/contrastar-wayland.py con BLINDTEXT_PRUEBA_CAPTURA=doble-simple. Ese perfil existente configura dconf privado antes del bus/compositor; la sonda comprueba runtime, config y perfil antes de escribir fuentes de teclado. El nombre del perfil solo reutiliza el aislamiento; no mide doble toque.

El cliente C sin superficie toma un mapa xkb_v1, un único seat y tamaño<=1MiB, valida NUL y usa MAP_PRIVATE; cierra FD/mapeo/objetos/conexión. El contexto es GNOME recién creado y conocido en la sesión privada, no autenticación general del compositor cotidiano. No se conoce grupo global fuera del foco. Cambia fuentes a us/es, lee mapas hasta observar el esperado y contrasta código evdev39/XKB47 con GDK de la ventana enfocada. Grupo0 y máscaras0 son condiciones explícitas del ensayo; no se reconstruyen desde una tecla.

El controlador cierra RemoteDesktop y el proceso GTK en finally. El lanzador común retira bus, compositor y carpetas privadas. Mapas completos y logs de proceso quedan en el temporal de evidencia, no en Git; conservar hashes y resumen de observación en revisiones. Para registrar datos no nulos de audio usar otras sondas: aquí no se produce voz ni se mide latencia.
