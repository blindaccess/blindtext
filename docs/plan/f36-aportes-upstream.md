# f36: aportes upstream

objetivo: que blindtext no dependa de nombres ajenos, ayudando de paso a todo el ecosistema.

crates: ninguno, parches a otros proyectos.

depende de: f08, f22.

terminado cuando: las propuestas están enviadas, y su estado está en `docs/riesgos.md`.

cantidad de puntos: 17.

## puntos

- f36.001: proponer en at-spi2-core y gnome un mecanismo general para autorizar lectores en `KeyboardMonitor`.
- f36.002: proponer el mismo cambio en mutter.
- f36.003: proponer el mismo cambio en kwin.
- f36.004: proponer en chromium una detección general de lector de pantalla.
- f36.005: proponer exponer `org.a11y.Status` como señal de lector activo.
- f36.006: proponer la conexión directa en gtk4.
- f36.007: proponer la conexión directa en qt.
- f36.008: proponer propiedades dentro del evento en gtk4 y qt.
- f36.009: reportar la firma vieja de `GetItems` en qt.
- f36.010: reportar la señal `uUshade`.
- f36.011: reportar el comentario desactualizado de `RegisterEvent`.
- f36.012: seguir el avance de newton, y probar el prototipo `WaylandNewton/orca`.
- f36.013: implementar `FuenteAccesible` sobre newton cuando el protocolo se cierre.
- f36.014: contribuir voces rioplatenses si el usuario decide entrenar una.
- f36.015: sumarse a la comunidad de accesibilidad de linux y mostrar mediciones.
- f36.100: proponer en at-spi2-core que `GetRegisteredEvents` devuelva también las propiedades, con firma `a(ssas)`: el bridge ya la acepta y `registry.c` entrega solo `(ss)`.
- f36.016: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
