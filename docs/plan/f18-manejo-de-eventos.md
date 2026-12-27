# f18: manejo de eventos

objetivo: cubrir cada evento, con su prioridad y su regla para descartar repetidos.

crates: `aplicacion`, `infraestructura_atspi`.

depende de: f11.

terminado cuando: cada evento tiene manejador o una decisión escrita de ignorarlo.

cantidad de puntos: 60.

## puntos

- f18.001: manejar `Object.PropertyChange`, evento `object:property-change:<propiedad>`: cambió nombre, descripción, rol, valor, padre, tabla; invalida el espejo y anuncia si afecta al foco. prioridad inicial normal, baja si es descripción. incluye prueba con evento real y regla para unir repetidos.
- f18.002: manejar `Object.BoundsChanged`, evento `object:bounds-changed`: cambió la caja; solo mouse y revisión plana. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.003: manejar `Object.LinkSelected`, evento `object:link-selected`: se seleccionó un enlace. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.004: manejar `Object.StateChanged`, evento `object:state-changed:<estado>`: cambió un estado; `focused` es el evento más importante del lector. prioridad inicial alta para focused. incluye prueba con evento real y regla para unir repetidos.
- f18.005: manejar `Object.ChildrenChanged`, evento `object:children-changed:add o remove`: cambió la lista de hijos; base de regiones vivas y del espejo. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.006: manejar `Object.VisibleDataChanged`, evento `object:visible-data-changed`: cambió el contenido visible; invalida revisión plana. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.007: manejar `Object.SelectionChanged`, evento `object:selection-changed`: cambió la selección de hijos. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.008: manejar `Object.ModelChanged`, evento `object:model-changed`: cambió el modelo de una tabla o lista. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.009: manejar `Object.ActiveDescendantChanged`, evento `object:active-descendant-changed`: cambió el descendiente activo; equivale a foco en listas y árboles. prioridad inicial alta. incluye prueba con evento real y regla para unir repetidos.
- f18.010: manejar `Object.Announcement`, evento `object:announcement`: la aplicación pide anunciar un mensaje; detail1 trae la cortesía. prioridad inicial máxima si es asertivo. incluye prueba con evento real y regla para unir repetidos.
- f18.011: manejar `Object.AttributesChanged`, evento `object:attributes-changed`: cambiaron atributos del objeto. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.012: manejar `Object.RowInserted`, evento `object:row-inserted`: se insertó una fila. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.013: manejar `Object.RowReordered`, evento `object:row-reordered`: se reordenaron filas. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.014: manejar `Object.RowDeleted`, evento `object:row-deleted`: se borró una fila. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.015: manejar `Object.ColumnInserted`, evento `object:column-inserted`: se insertó una columna. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.016: manejar `Object.ColumnReordered`, evento `object:column-reordered`: se reordenaron columnas. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.017: manejar `Object.ColumnDeleted`, evento `object:column-deleted`: se borró una columna. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.018: manejar `Object.TextBoundsChanged`, evento `object:text-bounds-changed`: cambiaron las cajas de texto. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.019: manejar `Object.TextSelectionChanged`, evento `object:text-selection-changed`: cambió la selección de texto; se presenta antes que el cursor. prioridad inicial media. incluye prueba con evento real y regla para unir repetidos.
- f18.020: manejar `Object.TextChanged`, evento `object:text-changed:insert o delete`: se insertó o borró texto; eco de lo escrito y terminales. prioridad inicial media alta, máxima en región viva asertiva. incluye prueba con evento real y regla para unir repetidos.
- f18.021: manejar `Object.TextAttributesChanged`, evento `object:text-attributes-changed`: cambiaron atributos de texto. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.022: manejar `Object.TextCaretMoved`, evento `object:text-caret-moved`: se movió el cursor; detail1 es la posición nueva. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.023: manejar `Window.PropertyChange`, evento `window:property-change`: cambió una propiedad de la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.024: manejar `Window.Minimize`, evento `window:minimize`: se minimizó la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.025: manejar `Window.Maximize`, evento `window:maximize`: se maximizó la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.026: manejar `Window.Restore`, evento `window:restore`: se restauró la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.027: manejar `Window.Close`, evento `window:close`: se cerró la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.028: manejar `Window.Create`, evento `window:create`: se creó una ventana; dispara el armado del espejo. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.029: manejar `Window.Reparent`, evento `window:reparent`: cambió el padre de la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.030: manejar `Window.DesktopCreate`, evento `window:desktop-create`: se creó un escritorio. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.031: manejar `Window.DesktopDestroy`, evento `window:desktop-destroy`: se destruyó un escritorio. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.032: manejar `Window.Destroy`, evento `window:destroy`: se destruyó la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.033: manejar `Window.Activate`, evento `window:activate`: cambió la ventana activa; se anuncia y define el filtro de eventos. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.034: manejar `Window.Deactivate`, evento `window:deactivate`: la ventana dejó de estar activa. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.035: manejar `Window.Raise`, evento `window:raise`: la ventana pasó al frente. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.036: manejar `Window.Lower`, evento `window:lower`: la ventana pasó atrás. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.037: manejar `Window.Move`, evento `window:move`: se movió la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.038: manejar `Window.Resize`, evento `window:resize`: cambió el tamaño de la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.039: manejar `Window.Shade`, evento `window:shade`: se plegó la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.040: manejar `Window.uUshade`, evento `sin cadena confirmada`: el nombre está mal escrito en el xml oficial y ningún emisor del repositorio lo usa; aceptarlo sin depender de él. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.041: manejar `Window.Restyle`, evento `window:restyle`: cambió el estilo de la ventana. prioridad inicial máxima. incluye prueba con evento real y regla para unir repetidos.
- f18.042: manejar `Mouse.Abs`, evento `mouse:abs`: posición absoluta del mouse; no confiable en wayland. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.043: manejar `Mouse.Rel`, evento `mouse:rel`: movimiento relativo del mouse; no confiable en wayland. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.044: manejar `Mouse.Button`, evento `mouse:button`: botón del mouse. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.045: manejar `Keyboard.Modifiers`, evento `keyboard:modifiers`: cambiaron los modificadores. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.046: manejar `Terminal.LineChanged`, evento `terminal:line-changed`: cambió una línea de la terminal. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.047: manejar `Terminal.ColumncountChanged`, evento `terminal:columncount-changed`: cambió el ancho de la terminal. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.048: manejar `Terminal.LinecountChanged`, evento `terminal:linecount-changed`: cambió el alto de la terminal. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.049: manejar `Terminal.ApplicationChanged`, evento `terminal:application-changed`: cambió la aplicación de la terminal. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.050: manejar `Terminal.CharwidthChanged`, evento `terminal:charwidth-changed`: cambió el ancho de carácter. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.051: manejar `Document.LoadComplete`, evento `document:load-complete`: terminó de cargar la página; arranca el resumen o decir todo. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.052: manejar `Document.Reload`, evento `document:reload`: se recargó el documento. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.053: manejar `Document.LoadStopped`, evento `document:load-stopped`: se canceló la carga. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.054: manejar `Document.ContentChanged`, evento `document:content-changed`: cambió el contenido del documento. prioridad inicial baja. incluye prueba con evento real y regla para unir repetidos.
- f18.055: manejar `Document.AttributesChanged`, evento `document:attributes-changed`: cambiaron atributos del documento. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.056: manejar `Document.PageChanged`, evento `document:page-changed`: cambió de página; se pueden descartar repetidos. prioridad inicial normal. incluye prueba con evento real y regla para unir repetidos.
- f18.057: manejar `Focus.Focus`, evento `focus:`: foco legado; usar `object:state-changed:focused`. prioridad inicial alta. incluye prueba con evento real y regla para unir repetidos.
- f18.058: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f18.059: Definir la contrapresión del canal de eventos: al llenarse se descartan primero los eventos de prioridad baja y se marca el espejo de esa aplicación como desactualizado; un evento de foco nunca se pierde. Probar con una tormenta de 100.000 eventos.
- f18.060: Dar a cada manejador un tope de tiempo declarado y un contador de excesos; ningún manejador hace un viaje d-bus sincrónico.
