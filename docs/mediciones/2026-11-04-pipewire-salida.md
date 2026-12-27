# comprobación del canal de salida mono

- vm201 linux x86_64, pipewire estándar1.6.11 en prefijo privado, sumidero nulo y enlaces explícitos sin session manager. código y logs en ../revisiones/2026-11-04-pipewire-salida/.
- dos streams consecutivos en el mismo proceso; peticiones node.latency128/48000 y256/48000 comprobadas en propiedades del grafo. no equivalen a latencia efectiva ni medición de dispositivo.
- por stream se precargan1024muestras0.0625 en el anillo existente; el procesador observado recibe4096muestras en cuatro callbacks,1024no cero y máximo0.0625. el resto es silencio. valores finitos y acotados; cierre repetido y destructor del procesador en control comprobados, sin callbacks nuevos observados durante20ms después de cerrar.
- esta es evidencia funcional del anillo→procesador→callback y de configuración/cierre en este entorno. no captura señal en el sumidero, no reproduce hardware, no mide latencia ni reservas del callback completo, estabilidad24h o rendimiento bajo carga. miri solo ejercita fixtures locales de memoria, no código c.
