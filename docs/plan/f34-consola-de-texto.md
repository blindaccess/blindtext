# f34: consola de texto

objetivo: que la computadora hable antes de que exista un escritorio, también con voz neuronal.

crates: `infraestructura_consola`, `ffi_linux`, `aplicacion`.

depende de: f09, f10, f12.

terminado cuando: en una tty sin escritorio el usuario lee y escribe con blindtext.

cantidad de puntos: 18.

## puntos

- f34.001: leer `/dev/vcsu` y `/dev/vcsa` con su encabezado.
- f34.002: detectar cambios con `poll` en el dispositivo vcs.
- f34.003: detectar cambio de consola con `VT_WAITEVENT`.
- f34.004: calcular diferencias de pantalla sin leer de más.
- f34.005: hablar lo nuevo, por línea.
- f34.006: seguir el cursor.
- f34.007: leer teclas por `evdev` en tty.
- f34.008: implementar revisión de pantalla.
- f34.009: implementar modo `softsynth`: leer `/dev/softsynthu` y hablar por blindtext.
- f34.010: responder índices por `write`.
- f34.011: interpretar los comandos embebidos de speakup.
- f34.012: cargar `speakup_soft` con `speakup.synth=soft`.
- f34.013: salir por alsa directo si no hay pipewire.
- f34.014: crear un servicio de sistema para arranque temprano.
- f34.015: probar en consola de recuperación.
- f34.016: probar cambio entre escritorio y consola sin dejar el audio tomado.
- f34.017: evaluar brltty en consola como compañero.
- f34.018: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
