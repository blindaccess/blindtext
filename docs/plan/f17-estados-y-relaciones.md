# f17: estados y relaciones

objetivo: cubrir cada estado y cada relación del protocolo.

crates: `dominio`, `mensajes`, `aplicacion`.

depende de: f16.

terminado cuando: cada estado y relación tiene comportamiento y prueba.

cantidad de puntos: 68.

## puntos

- f17.001: usar `ATSPI_STATE_INVALID`, valor 0, como dato interno, con prueba de qué decisiones cambia.
- f17.002: usar `ATSPI_STATE_ACTIVE`, valor 1, como dato interno, con prueba de qué decisiones cambia.
- f17.003: usar `ATSPI_STATE_ARMED`, valor 2, como dato interno, con prueba de qué decisiones cambia.
- f17.004: anunciar `ATSPI_STATE_BUSY`, valor 3, al enfocar y al cambiar: se dice ocupado, con su frase opuesta cuando corresponda.
- f17.005: anunciar `ATSPI_STATE_CHECKED`, valor 4, al enfocar y al cambiar: se dice marcado, con su frase opuesta cuando corresponda.
- f17.006: anunciar `ATSPI_STATE_COLLAPSED`, valor 5, al enfocar y al cambiar: se dice contraído, con su frase opuesta cuando corresponda.
- f17.007: usar `ATSPI_STATE_DEFUNCT`, valor 6, como dato interno, con prueba de qué decisiones cambia.
- f17.008: anunciar `ATSPI_STATE_EDITABLE`, valor 7, al enfocar y al cambiar: se dice editable, con su frase opuesta cuando corresponda.
- f17.009: usar `ATSPI_STATE_ENABLED`, valor 8, como dato interno, con prueba de qué decisiones cambia.
- f17.010: usar `ATSPI_STATE_EXPANDABLE`, valor 9, como dato interno, con prueba de qué decisiones cambia.
- f17.011: anunciar `ATSPI_STATE_EXPANDED`, valor 10, al enfocar y al cambiar: se dice expandido, con su frase opuesta cuando corresponda.
- f17.012: usar `ATSPI_STATE_FOCUSABLE`, valor 11, como dato interno, con prueba de qué decisiones cambia.
- f17.013: usar `ATSPI_STATE_FOCUSED`, valor 12, como dato interno, con prueba de qué decisiones cambia.
- f17.014: usar `ATSPI_STATE_HAS_TOOLTIP`, valor 13, como dato interno, con prueba de qué decisiones cambia.
- f17.015: anunciar `ATSPI_STATE_HORIZONTAL`, valor 14, al enfocar y al cambiar: se dice horizontal, con su frase opuesta cuando corresponda.
- f17.016: anunciar `ATSPI_STATE_ICONIFIED`, valor 15, al enfocar y al cambiar: se dice minimizado, con su frase opuesta cuando corresponda.
- f17.017: anunciar `ATSPI_STATE_MODAL`, valor 16, al enfocar y al cambiar: se dice modal, con su frase opuesta cuando corresponda.
- f17.018: anunciar `ATSPI_STATE_MULTI_LINE`, valor 17, al enfocar y al cambiar: se dice varias líneas, con su frase opuesta cuando corresponda.
- f17.019: anunciar `ATSPI_STATE_MULTISELECTABLE`, valor 18, al enfocar y al cambiar: se dice selección múltiple, con su frase opuesta cuando corresponda.
- f17.020: usar `ATSPI_STATE_OPAQUE`, valor 19, como dato interno, con prueba de qué decisiones cambia.
- f17.021: anunciar `ATSPI_STATE_PRESSED`, valor 20, al enfocar y al cambiar: se dice presionado, con su frase opuesta cuando corresponda.
- f17.022: usar `ATSPI_STATE_RESIZABLE`, valor 21, como dato interno, con prueba de qué decisiones cambia.
- f17.023: usar `ATSPI_STATE_SELECTABLE`, valor 22, como dato interno, con prueba de qué decisiones cambia.
- f17.024: anunciar `ATSPI_STATE_SELECTED`, valor 23, al enfocar y al cambiar: se dice seleccionado, con su frase opuesta cuando corresponda.
- f17.025: usar `ATSPI_STATE_SENSITIVE`, valor 24, como dato interno, con prueba de qué decisiones cambia.
- f17.026: usar `ATSPI_STATE_SHOWING`, valor 25, como dato interno, con prueba de qué decisiones cambia.
- f17.027: usar `ATSPI_STATE_SINGLE_LINE`, valor 26, como dato interno, con prueba de qué decisiones cambia.
- f17.028: usar `ATSPI_STATE_STALE`, valor 27, como dato interno, con prueba de qué decisiones cambia.
- f17.029: usar `ATSPI_STATE_TRANSIENT`, valor 28, como dato interno, con prueba de qué decisiones cambia.
- f17.030: anunciar `ATSPI_STATE_VERTICAL`, valor 29, al enfocar y al cambiar: se dice vertical, con su frase opuesta cuando corresponda.
- f17.031: usar `ATSPI_STATE_VISIBLE`, valor 30, como dato interno, con prueba de qué decisiones cambia.
- f17.032: usar `ATSPI_STATE_MANAGES_DESCENDANTS`, valor 31, como dato interno, con prueba de qué decisiones cambia.
- f17.033: anunciar `ATSPI_STATE_INDETERMINATE`, valor 32, al enfocar y al cambiar: se dice parcialmente marcado, con su frase opuesta cuando corresponda.
- f17.034: anunciar `ATSPI_STATE_REQUIRED`, valor 33, al enfocar y al cambiar: se dice obligatorio, con su frase opuesta cuando corresponda.
- f17.035: anunciar `ATSPI_STATE_TRUNCATED`, valor 34, al enfocar y al cambiar: se dice truncado, con su frase opuesta cuando corresponda.
- f17.036: usar `ATSPI_STATE_ANIMATED`, valor 35, como dato interno, con prueba de qué decisiones cambia.
- f17.037: anunciar `ATSPI_STATE_INVALID_ENTRY`, valor 36, al enfocar y al cambiar: se dice valor inválido, con su frase opuesta cuando corresponda.
- f17.038: anunciar `ATSPI_STATE_SUPPORTS_AUTOCOMPLETION`, valor 37, al enfocar y al cambiar: se dice con autocompletado, con su frase opuesta cuando corresponda.
- f17.039: usar `ATSPI_STATE_SELECTABLE_TEXT`, valor 38, como dato interno, con prueba de qué decisiones cambia.
- f17.040: anunciar `ATSPI_STATE_IS_DEFAULT`, valor 39, al enfocar y al cambiar: se dice predeterminado, con su frase opuesta cuando corresponda.
- f17.041: anunciar `ATSPI_STATE_VISITED`, valor 40, al enfocar y al cambiar: se dice visitado, con su frase opuesta cuando corresponda.
- f17.042: usar `ATSPI_STATE_CHECKABLE`, valor 41, como dato interno, con prueba de qué decisiones cambia.
- f17.043: anunciar `ATSPI_STATE_HAS_POPUP`, valor 42, al enfocar y al cambiar: se dice con menú, con su frase opuesta cuando corresponda.
- f17.044: anunciar `ATSPI_STATE_READ_ONLY`, valor 43, al enfocar y al cambiar: se dice solo lectura, con su frase opuesta cuando corresponda.
- f17.045: resolver la relación `ATSPI_RELATION_NULL`, valor 0: sin relación.
- f17.046: resolver la relación `ATSPI_RELATION_LABEL_FOR`, valor 1: es la etiqueta de otro objeto.
- f17.047: resolver la relación `ATSPI_RELATION_LABELLED_BY`, valor 2: está etiquetado por otro objeto; es la fuente principal del nombre hablado.
- f17.048: resolver la relación `ATSPI_RELATION_CONTROLLER_FOR`, valor 3: controla a otro objeto.
- f17.049: resolver la relación `ATSPI_RELATION_CONTROLLED_BY`, valor 4: es controlado por otro objeto.
- f17.050: resolver la relación `ATSPI_RELATION_MEMBER_OF`, valor 5: pertenece a un grupo; da 'dos de cinco' en botones de opción.
- f17.051: resolver la relación `ATSPI_RELATION_TOOLTIP_FOR`, valor 6: es el mensaje emergente de otro objeto.
- f17.052: resolver la relación `ATSPI_RELATION_NODE_CHILD_OF`, valor 7: es hijo en un árbol lógico; da el nivel en árboles.
- f17.053: resolver la relación `ATSPI_RELATION_NODE_PARENT_OF`, valor 8: es padre en un árbol lógico.
- f17.054: resolver la relación `ATSPI_RELATION_EXTENDED`, valor 9: relación propia de la aplicación.
- f17.055: resolver la relación `ATSPI_RELATION_FLOWS_TO`, valor 10: el contenido sigue en otro objeto; lo usa decir todo.
- f17.056: resolver la relación `ATSPI_RELATION_FLOWS_FROM`, valor 11: el contenido viene de otro objeto.
- f17.057: resolver la relación `ATSPI_RELATION_SUBWINDOW_OF`, valor 12: es subventana de otro objeto.
- f17.058: resolver la relación `ATSPI_RELATION_EMBEDS`, valor 13: incrusta a otro objeto; une ventanas con documentos.
- f17.059: resolver la relación `ATSPI_RELATION_EMBEDDED_BY`, valor 14: está incrustado en otro objeto.
- f17.060: resolver la relación `ATSPI_RELATION_POPUP_FOR`, valor 15: es emergente de otro objeto.
- f17.061: resolver la relación `ATSPI_RELATION_PARENT_WINDOW_OF`, valor 16: es ventana padre de otra.
- f17.062: resolver la relación `ATSPI_RELATION_DESCRIPTION_FOR`, valor 17: describe a otro objeto.
- f17.063: resolver la relación `ATSPI_RELATION_DESCRIBED_BY`, valor 18: está descrito por otro objeto; se habla después del nombre.
- f17.064: resolver la relación `ATSPI_RELATION_DETAILS`, valor 19: tiene detalles en otro objeto.
- f17.065: resolver la relación `ATSPI_RELATION_DETAILS_FOR`, valor 20: aporta detalles a otro objeto.
- f17.066: resolver la relación `ATSPI_RELATION_ERROR_MESSAGE`, valor 21: su mensaje de error está en otro objeto; se habla al quedar inválido.
- f17.067: resolver la relación `ATSPI_RELATION_ERROR_FOR`, valor 22: es el mensaje de error de otro objeto.
- f17.068: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
