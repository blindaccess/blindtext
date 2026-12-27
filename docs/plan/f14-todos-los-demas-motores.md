# f14: todos los demás motores

objetivo: poder usar cualquier voz instalada en linux, con el mismo puerto.

crates: `infraestructura_voz`.

depende de: f10.

terminado cuando: desde el modo de preferencias se elige speech dispatcher, spiel o cualquier motor directo.

cantidad de puntos: 21.

## puntos

- f14.001: escribir el cliente ssip por socket unix.
- f14.002: implementar `SPEAK`, `STOP`, `CANCEL`, `CHAR`, `KEY` y `SOUND_ICON`.
- f14.003: implementar `SET` de voz, idioma, velocidad, tono, volumen y puntuación.
- f14.004: listar módulos y voces.
- f14.005: recibir eventos de inicio, fin e índice.
- f14.006: escuchar conexiones de speech dispatcher por socket de systemd.
- f14.007: escribir el cliente spiel con `org.freedesktop.Speech.Provider`.
- f14.008: descubrir proveedores.
- f14.009: llamar a `Synthesize` pasando un descriptor por `SCM_RIGHTS`.
- f14.010: leer el audio del descriptor al anillo.
- f14.011: exponer las voces de blindtext como proveedor spiel.
- f14.012: exponer las voces de blindtext como módulo de speech dispatcher.
- f14.013: agregar rhvoice directo.
- f14.014: agregar flite directo.
- f14.015: agregar festival por su servidor.
- f14.016: agregar svox pico directo.
- f14.017: agregar mbrola por espeak-ng.
- f14.018: evaluar voces comerciales por módulo de speech dispatcher.
- f14.019: medir el primer audio de cada motor.
- f14.020: documentar cuál conviene para cada caso.
- f14.021: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
