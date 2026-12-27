# f23: firefox y thunderbird

objetivo: firefox funciona solo, y se activa aunque arranque antes que el lector.

crates: `aplicacion`.

depende de: f21.

terminado cuando: las páginas de prueba dan el mismo resultado que en chromium, salvo diferencias documentadas.

cantidad de puntos: 12.

## puntos

- f23.001: comprobar la activación en vivo con `IsEnabled`.
- f23.002: comprobar el sufijo `:system`.
- f23.003: portar `_on_focused_changed` de gecko.
- f23.004: portar `_on_showing_changed` de gecko.
- f23.005: corregir la unión de líneas por el error de escalado de gecko.
- f23.006: verificar conexión directa.
- f23.007: probar interfaz de firefox: menús, barra de direcciones, pestañas.
- f23.008: probar lectura de thunderbird: lista de mensajes, cuerpo, redacción.
- f23.009: portar lo que tiene `scripts/apps/Thunderbird`.
- f23.010: medir contra orca.
- f23.011: marcar el hito 4.
- f23.012: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
