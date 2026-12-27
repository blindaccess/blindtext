# f21: documentos web

objetivo: leer la web como un documento, con modo navegación y modo foco.

crates: `aplicacion`, `dominio`, `infraestructura_atspi`.

depende de: f20.

terminado cuando: un conjunto fijo de páginas se recorre igual o mejor que con orca, con la comparación del grabador.

cantidad de puntos: 47.

## puntos

- f21.001: detectar documentos con `ATSPI_ROLE_DOCUMENT_WEB`.
- f21.002: mantener un cursor propio por documento.
- f21.003: construir el contenido lineal por líneas.
- f21.004: unir objetos en una misma línea visual.
- f21.005: recorrer texto con objetos incrustados usando `Hypertext`.
- f21.006: resolver el carácter de objeto `U+FFFC`.
- f21.007: mover el cursor con `Text.SetCaretOffset`.
- f21.008: implementar la navegación con cursor del lector.
- f21.009: implementar modo navegación y modo foco.
- f21.010: cambiar de modo automáticamente por rol.
- f21.011: anunciar el cambio de modo con sonido.
- f21.012: fijar modo navegación o foco por pedido del usuario.
- f21.013: manejar `contenteditable`.
- f21.014: manejar `aria-activedescendant`.
- f21.015: implementar navegación estructural con `Collection.GetMatches`.
- f21.016: usar `GetMatchesFrom` y `GetMatchesTo` para siguiente y anterior.
- f21.017: caer a recorrer el espejo cuando `Collection` falle.
- f21.018: guardar en el espejo los resultados por documento.
- f21.019: invalidar esos resultados con `children-changed`.
- f21.020: listar títulos, enlaces, formularios y demás en listas navegables habladas.
- f21.021: implementar regiones vivas con `container-live`, `container-relevant` y `container-atomic`.
- f21.022: manejar la cortesía de regiones vivas.
- f21.023: filtrar repetidos en regiones vivas.
- f21.024: recordar los últimos mensajes de regiones vivas.
- f21.025: anunciar entrada y salida de listas, tablas, citas, formularios y puntos de referencia.
- f21.026: leer `xml-roles` para puntos de referencia.
- f21.027: leer `posinset` y `setsize`.
- f21.028: leer tablas web con `colindex`, `rowindex` y sus textos.
- f21.029: presentar atributos de aria: `current`, `invalid`, `roledescription`, `keyshortcuts`, `haspopup`.
- f21.030: presentar errores de formularios con `ERROR_MESSAGE`.
- f21.031: presentar detalles con `DETAILS`.
- f21.032: presentar sugerencias, inserciones y borrados.
- f21.033: presentar imágenes y su texto alternativo.
- f21.034: leer el resumen de la página al cargar.
- f21.035: iniciar decir todo opcional al cargar.
- f21.036: restaurar la posición al volver a una página.
- f21.037: manejar iframes.
- f21.038: manejar enlaces dentro de la misma página.
- f21.039: distinguir enlaces visitados.
- f21.040: manejar elementos clicables sin rol.
- f21.041: manejar listas virtualizadas y desplazamiento infinito.
- f21.042: manejar diálogos modales con `aria-modal`.
- f21.043: grabar las páginas de prueba en servidor local.
- f21.044: crear casos de prueba por cada elemento de la navegación estructural.
- f21.045: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f21.046: Armar en segundo plano un índice propio del documento (encabezados, enlaces, campos de formulario y tablas) desde el espejo, mantenido por eventos, para que saltar al próximo elemento cueste cero viajes; medir en una página de 10.000 nodos contra orca.
- f21.047: Armar el documento virtual de forma incremental: primero lo que rodea al cursor y el resto en segundo plano, con prioridad baja y cancelable; medir el tiempo desde `document:load-complete` hasta poder leer.
