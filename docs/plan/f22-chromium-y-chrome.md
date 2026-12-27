# f22: chromium y chrome

objetivo: chromium funciona solo, sin que el usuario toque nada.

crates: `aplicacion`, `arranque`.

depende de: f21.

terminado cuando: una instalación limpia de chromium y chrome se lee completa al abrirse.

cantidad de puntos: 22.

## puntos

- f22.001: confirmar que `--compatibilidad orca` hace que `IsOrcaProcess` dé verdadero.
- f22.002: comprobar el modo con `chrome://accessibility`.
- f22.003: comprobar que llega `kScreenReader`.
- f22.004: resolver la primera llave si chromium arrancó antes que el lector.
- f22.005: avisar con voz cuando una aplicación chromium abierta necesita reiniciarse.
- f22.006: probar `--force-renderer-accessibility` en cada paquete.
- f22.007: probar con wayland nativo en ozone.
- f22.008: comparar árbol at-spi contra `getFullAXTree` en la prueba de paridad.
- f22.009: verificar conexión directa por atk-adaptor.
- f22.010: verificar propiedades dentro del evento.
- f22.011: portar el comportamiento de `_on_caret_moved`.
- f22.012: portar `_on_children_added` y `_on_children_removed`.
- f22.013: portar `_on_focused_changed`.
- f22.014: portar `_on_selected_changed`.
- f22.015: portar `_on_text_selection_changed`.
- f22.016: portar `_on_window_activated`.
- f22.017: probar menús, omnibox, pestañas y diálogos del propio navegador.
- f22.018: medir flechas en páginas largas contra orca.
- f22.019: probar pdf integrado.
- f22.020: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## puntos agregados el 2026-11-03

salen de las críticas de usuarios a orca, ver `docs/revisiones/2026-11-03-criticas-orca-claude.md`. van antes del punto de cierre de la fase, aunque su número sea mayor.

- f22.021: unir y acotar las ráfagas de eventos de chromium (texto insertado, hijos cambiados, propiedades) por objeto y por ventana corta de tiempo, sin bloquear el hilo de eventos ni perder el último estado; el foco y los avisos asertivos no esperan.
- f22.022: medir la presentación de un texto plano enorme en chromium contra orca, que documenta una demora grande por esas ráfagas, y guardar el número en `docs/mediciones/`.
