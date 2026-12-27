# f28: braille

objetivo: línea braille al nivel de orca, con el mismo modelo de presentación.

crates: `infraestructura_braille`, `ffi_brlapi`, `ffi_louis`.

depende de: f20.

terminado cuando: con brltty y una línea real o simulada se navega, se edita y se usan los comandos de orca.

cantidad de puntos: 24.

## puntos

- f28.001: escribir `ffi_brlapi`.
- f28.002: escribir `ffi_louis`.
- f28.003: conectar con `brlapi_openConnection`.
- f28.004: leer el tamaño con `brlapi_getDisplaySize`.
- f28.005: entrar con `brlapi_enterTtyModeWithPath`.
- f28.006: integrar `brlapi_getFileDescriptor` al lazo.
- f28.007: escribir con `brlapi_write`, con cursor y regiones.
- f28.008: leer teclas con `brlapi_readKeyWithTimeout`.
- f28.009: traducir con `lou_translate` con mapa de posiciones.
- f28.010: elegir tablas de español.
- f28.011: implementar braille de computadora en el cursor.
- f28.012: implementar contracción.
- f28.013: desplazar a izquierda y derecha.
- f28.014: mover el cursor con teclas de ruta.
- f28.015: implementar generación braille por rol.
- f28.016: mostrar selección con puntos 7 y 8.
- f28.017: mostrar atributos de texto.
- f28.018: mostrar mensajes breves con tiempo.
- f28.019: manejar barras de progreso.
- f28.020: reconectar si brltty se reinicia.
- f28.021: mostrar por voz un monitor braille para pruebas.
- f28.022: probar con la simulación de brltty.
- f28.023: probar con una línea real.
- f28.024: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
