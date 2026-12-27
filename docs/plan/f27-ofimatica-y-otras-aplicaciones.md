# f27: ofimática y otras aplicaciones

objetivo: libreoffice y aplicaciones con reglas propias en orca.

crates: `aplicacion`.

depende de: f26.

terminado cuando: writer, calc e impress se usan en los casos normales, con paridad frente a orca.

cantidad de puntos: 22.

## puntos

- f27.001: portar `scripts/apps/soffice`.
- f27.002: leer celdas de calc con coordenadas.
- f27.003: leer fórmulas con `present_cell_formula`.
- f27.004: anunciar rangos seleccionados.
- f27.005: leer encabezados dinámicos.
- f27.006: navegar writer con cursor.
- f27.007: leer comentarios y cambios rastreados.
- f27.008: probar impress.
- f27.009: portar `scripts/apps/evolution`.
- f27.010: portar `scripts/apps/gajim`.
- f27.011: portar `scripts/apps/pidgin`.
- f27.012: portar `scripts/apps/smuxi-frontend-gnome`.
- f27.013: implementar el presentador de chat con historial por sala.
- f27.014: probar evince y lectores de pdf.
- f27.015: probar vlc y reproductores.
- f27.016: probar gimp hasta donde sea accesible.
- f27.017: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

## puntos agregados el 2026-11-03

salen de las críticas de usuarios a orca, ver `docs/revisiones/2026-11-03-criticas-orca-claude.md`. van antes del punto de cierre de la fase, aunque su número sea mayor.

- f27.018: elegir un motor de ocr local para español, sin nube, por ejemplo tesseract u onnx con openvino de f13, midiendo precisión y tiempo en capturas reales; decisión anotada en `docs/decisiones.md`.
- f27.019: capturar la ventana con foco o una región en wayland por el portal `org.freedesktop.portal.Screenshot` o `ScreenCast`, con permiso explícito del usuario; copiar sus xml a `interfaces/portales/` como en f03.003.
- f27.020: reconocer la captura y presentar el texto como documento navegable, con la posición de cada palabra, línea y bloque.
- f27.021: mover el mouse o hacer clic sobre una palabra reconocida, usando la posición del ocr.
- f27.022: ofrecer ocr a pedido con un comando, y avisar cuando el objeto con foco no expone texto por at-spi, sugiriendo el ocr sin lanzarlo solo.
