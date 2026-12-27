# f38: seguridad y privacidad

objetivo: un lector ve todo lo que hace el usuario. eso se protege.

crates: todos.

depende de: f33.

terminado cuando: la revisión pasa, sin contraseñas en registros, sin red y con entradas validadas.

cantidad de puntos: 17.

## puntos

- f38.001: auditar que nunca se hable ni se guarde `ATSPI_ROLE_PASSWORD_TEXT`.
- f38.002: tratar `aria` con `type=password` en web igual.
- f38.003: quitar teclas y textos de los registros por defecto.
- f38.004: marcar el modo depuración con aviso hablado.
- f38.005: prohibir red en el proceso principal con el perfil del servicio.
- f38.006: aplicar endurecimiento de systemd a los servicios.
- f38.007: reducir permisos de `captura_teclado`.
- f38.008: validar todo lo que llega por d-bus.
- f38.009: correr fuzzing sobre decodificadores de voz y configuración.
- f38.010: verificar suma de cada voz descargada.
- f38.011: correr `cargo audit` y `cargo deny check`.
- f38.012: revisar cada bloque `unsafe` contra su invariante.
- f38.013: correr `miri` donde se pueda.
- f38.014: correr sanitizadores en `concurrencia` y en los `ffi_*`.
- f38.015: revisar el servicio de control: quién puede llamarlo.
- f38.016: documentar el modelo de amenazas.
- f38.017: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
