# f19: texto y edición

objetivo: escribir y editar con el lector al lado, con todos los detalles de orca.

crates: `aplicacion`, `dominio`.

depende de: f11.

terminado cuando: escribir y corregir un documento largo es cómodo, y la paridad con orca pasa en los editores de prueba.

cantidad de puntos: 61.

## puntos

- f19.001: distinguir cursor movido por el usuario de cursor movido solo.
- f19.002: decidir qué unidad se presenta según la tecla que movió el cursor.
- f19.003: presentar carácter, palabra y línea al navegar.
- f19.004: presentar selección agregada y quitada.
- f19.005: presentar selección por varios objetos con `Document.GetTextSelections`.
- f19.006: presentar texto copiado, cortado y pegado.
- f19.007: presentar borrado hacia atrás y hacia adelante.
- f19.008: presentar eco de carácter, palabra y oración.
- f19.009: silenciar eco en `ATSPI_ROLE_PASSWORD_TEXT`.
- f19.010: presentar errores de ortografía con `text-spelling`, atributo y sonido.
- f19.011: recorrer y presentar correcciones del corrector ortográfico.
- f19.012: presentar sangría.
- f19.013: presentar cambios de atributos de texto al moverse.
- f19.014: leer atributos del carácter a pedido.
- f19.015: manejar autocompletado en línea.
- f19.016: manejar autocompletado en lista emergente.
- f19.017: manejar métodos de entrada.
- f19.018: unificar eventos de texto repetidos.
- f19.019: distinguir `object:text-changed` del usuario y del sistema con `:system`.
- f19.020: manejar campos que reemplazan todo su contenido por tecla.
- f19.021: probar en gtk3, gtk4, qt, firefox, chromium y libreoffice.
- f19.022: medir eco de carácter contra el objetivo.
- f19.023: presentar el atributo de texto `bg-color` al leer atributos y al cambiar.
- f19.024: presentar el atributo de texto `bg-full-height` al leer atributos y al cambiar.
- f19.025: presentar el atributo de texto `bg-stipple` al leer atributos y al cambiar.
- f19.026: presentar el atributo de texto `direction` al leer atributos y al cambiar.
- f19.027: presentar el atributo de texto `editable` al leer atributos y al cambiar.
- f19.028: presentar el atributo de texto `family-name` al leer atributos y al cambiar.
- f19.029: presentar el atributo de texto `fg-color` al leer atributos y al cambiar.
- f19.030: presentar el atributo de texto `fg-stipple` al leer atributos y al cambiar.
- f19.031: presentar el atributo de texto `font-effect` al leer atributos y al cambiar.
- f19.032: presentar el atributo de texto `indent` al leer atributos y al cambiar.
- f19.033: presentar el atributo de texto `invalid` al leer atributos y al cambiar.
- f19.034: presentar el atributo de texto `invisible` al leer atributos y al cambiar.
- f19.035: presentar el atributo de texto `justification` al leer atributos y al cambiar.
- f19.036: presentar el atributo de texto `language` al leer atributos y al cambiar.
- f19.037: presentar el atributo de texto `left-margin` al leer atributos y al cambiar.
- f19.038: presentar el atributo de texto `line-height` al leer atributos y al cambiar.
- f19.039: presentar el atributo de texto `paragraph-style` al leer atributos y al cambiar.
- f19.040: presentar el atributo de texto `pixels-above-lines` al leer atributos y al cambiar.
- f19.041: presentar el atributo de texto `pixels-below-lines` al leer atributos y al cambiar.
- f19.042: presentar el atributo de texto `pixels-inside-wrap` al leer atributos y al cambiar.
- f19.043: presentar el atributo de texto `right-margin` al leer atributos y al cambiar.
- f19.044: presentar el atributo de texto `rise` al leer atributos y al cambiar.
- f19.045: presentar el atributo de texto `scale` al leer atributos y al cambiar.
- f19.046: presentar el atributo de texto `size` al leer atributos y al cambiar.
- f19.047: presentar el atributo de texto `stretch` al leer atributos y al cambiar.
- f19.048: presentar el atributo de texto `strikethrough` al leer atributos y al cambiar.
- f19.049: presentar el atributo de texto `style` al leer atributos y al cambiar.
- f19.050: presentar el atributo de texto `text-decoration` al leer atributos y al cambiar.
- f19.051: presentar el atributo de texto `text-position` al leer atributos y al cambiar.
- f19.052: presentar el atributo de texto `text-rotation` al leer atributos y al cambiar.
- f19.053: presentar el atributo de texto `text-shadow` al leer atributos y al cambiar.
- f19.054: presentar el atributo de texto `text-spelling` al leer atributos y al cambiar.
- f19.055: presentar el atributo de texto `underline` al leer atributos y al cambiar.
- f19.056: presentar el atributo de texto `variant` al leer atributos y al cambiar.
- f19.057: presentar el atributo de texto `vertical-align` al leer atributos y al cambiar.
- f19.058: presentar el atributo de texto `weight` al leer atributos y al cambiar.
- f19.059: presentar el atributo de texto `wrap-mode` al leer atributos y al cambiar.
- f19.060: presentar el atributo de texto `writing-mode` al leer atributos y al cambiar.
- f19.061: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
