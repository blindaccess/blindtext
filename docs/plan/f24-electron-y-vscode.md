# f24: electron y vscode

objetivo: que el usuario pueda programar todo el día en vscode con blindtext. acá está el hito 5.

crates: `aplicacion`, `arranque`.

depende de: f22.

terminado cuando: editar, buscar, depurar, usar la terminal y el chat de vscode funciona, con latencia medida.

cantidad de puntos: 27.

## puntos

- f24.001: escribir `force-renderer-accessibility` en `argv.json` durante la instalación.
- f24.002: poner `editor.accessibilitySupport` en `on`.
- f24.003: cubrir `~/.vscode/` y `~/.vscode-oss/`.
- f24.004: detectar aplicaciones electron por nombre, porque `ToolkitName` dice `Chromium`.
- f24.005: crear reglas por aplicación para vscode.
- f24.006: probar con wayland nativo.
- f24.007: leer el editor por `Text` en el área oculta.
- f24.008: medir el movimiento de cursor con archivos de 100.000 líneas.
- f24.009: leer indentación con la preferencia del usuario.
- f24.010: leer errores y advertencias en la línea.
- f24.011: aprovechar `accessibility.signals.*` sin duplicar anuncios.
- f24.012: evitar doble voz entre regiones vivas de vscode y lector.
- f24.013: probar la vista accesible.
- f24.014: probar la ayuda de accesibilidad.
- f24.015: probar la paleta de comandos y selectores rápidos.
- f24.016: probar el explorador de archivos.
- f24.017: probar búsqueda global y resultados.
- f24.018: probar control de versiones y vista de cambios.
- f24.019: probar el depurador.
- f24.020: probar la terminal integrada.
- f24.021: probar el chat.
- f24.022: probar notebooks.
- f24.023: crear un perfil de verbosidad para programar.
- f24.024: leer código con puntuación completa y nombres separados.
- f24.025: probar otras aplicaciones electron comunes: slack, discord, obsidian.
- f24.026: probar aplicaciones tauri, que usan webkit.
- f24.027: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
