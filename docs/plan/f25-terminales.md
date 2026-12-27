# f25: terminales

objetivo: usar la terminal con lectura fluida, sin cortar por cada línea que entra.

crates: `aplicacion`.

depende de: f19.

terminado cuando: compilaciones largas, `git log` y programas interactivos se leen sin atraso.

cantidad de puntos: 16.

## puntos

- f25.001: detectar `ATSPI_ROLE_TERMINAL`.
- f25.002: leer texto nuevo por `object:text-changed:insert`.
- f25.003: agrupar ráfagas de salida.
- f25.004: controlar la velocidad de lectura en salidas enormes.
- f25.005: silenciar con una tecla sin perder lo anterior.
- f25.006: distinguir comandos de lo escrito por el usuario, como `treat_event_as_command`.
- f25.007: revisar el búfer con la revisión plana.
- f25.008: manejar `Event.Terminal`.
- f25.009: probar gnome terminal y ptyxis con vte.
- f25.010: probar konsole.
- f25.011: probar kitty, alacritty y foot, y documentar su accesibilidad real.
- f25.012: probar `vim`, `nano`, `htop` y `less`.
- f25.013: comparar con `scripts/terminal` de orca.
- f25.014: marcar el hito 5.
- f25.015: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f25.016: Agrupar la salida de la terminal en una ventana de tiempo adaptada al ritmo de llegada, y saltar al final cuando llega más texto del que la voz puede decir, como política configurable; medir el atraso de la voz respecto de la pantalla.
