# referencia 03: eventos de at-spi

fuente: `xml/Event.xml` de at-spi2-core 2.62.0, y prioridades de `src/orca/event_manager.py` de orca 51.2 como referencia.

todos los eventos tienen la misma forma por razones históricas, `siiva{sv}`:

- `s`: detalle, por ejemplo el nombre del estado en `StateChanged`.
- `i`: primer dato, por ejemplo 1 si el estado se prendió.
- `i`: segundo dato.
- `v`: variante con un valor, por ejemplo el texto insertado.
- `a{sv}`: propiedades que el lector pidió en `RegisterEvent`.

la ruta del mensaje es el objeto que emitió y el remitente es la aplicación. con eso se arma la referencia `(so)` sin consultar nada.

`RegisterEvent` usa la cadena de la columna evento: clase, tipo y detalle separados por dos puntos. el mensaje real llega con interfaz `org.a11y.atspi.Event.Clase` y miembro en formato `CamelCase`.

prioridades de orca, de mayor a menor: inmediata, máxima, más alta, alta, media alta, media, normal, más baja, baja. orca además descarta eventos viejos cuando llega uno más nuevo que los vuelve inútiles, y blindtext hace lo mismo antes de tocar memoria.

## `org.a11y.atspi.Event.Object`

- `PropertyChange`, evento `object:property-change:<propiedad>`: cambió nombre, descripción, rol, valor, padre, tabla; invalida el espejo y anuncia si afecta al foco. prioridad inicial: normal, baja si es descripción.
- `BoundsChanged`, evento `object:bounds-changed`: cambió la caja; solo mouse y revisión plana. prioridad inicial: baja.
- `LinkSelected`, evento `object:link-selected`: se seleccionó un enlace. prioridad inicial: normal.
- `StateChanged`, evento `object:state-changed:<estado>`: cambió un estado; `focused` es el evento más importante del lector. prioridad inicial: alta para focused.
- `ChildrenChanged`, evento `object:children-changed:add o remove`: cambió la lista de hijos; base de regiones vivas y del espejo. prioridad inicial: baja.
- `VisibleDataChanged`, evento `object:visible-data-changed`: cambió el contenido visible; invalida revisión plana. prioridad inicial: baja.
- `SelectionChanged`, evento `object:selection-changed`: cambió la selección de hijos. prioridad inicial: normal.
- `ModelChanged`, evento `object:model-changed`: cambió el modelo de una tabla o lista. prioridad inicial: baja.
- `ActiveDescendantChanged`, evento `object:active-descendant-changed`: cambió el descendiente activo; equivale a foco en listas y árboles. prioridad inicial: alta.
- `Announcement`, evento `object:announcement`: la aplicación pide anunciar un mensaje; detail1 trae la cortesía. prioridad inicial: máxima si es asertivo.
- `AttributesChanged`, evento `object:attributes-changed`: cambiaron atributos del objeto. prioridad inicial: normal.
- `RowInserted`, evento `object:row-inserted`: se insertó una fila. prioridad inicial: baja.
- `RowReordered`, evento `object:row-reordered`: se reordenaron filas. prioridad inicial: baja.
- `RowDeleted`, evento `object:row-deleted`: se borró una fila. prioridad inicial: baja.
- `ColumnInserted`, evento `object:column-inserted`: se insertó una columna. prioridad inicial: baja.
- `ColumnReordered`, evento `object:column-reordered`: se reordenaron columnas. prioridad inicial: baja.
- `ColumnDeleted`, evento `object:column-deleted`: se borró una columna. prioridad inicial: baja.
- `TextBoundsChanged`, evento `object:text-bounds-changed`: cambiaron las cajas de texto. prioridad inicial: baja.
- `TextSelectionChanged`, evento `object:text-selection-changed`: cambió la selección de texto; se presenta antes que el cursor. prioridad inicial: media.
- `TextChanged`, evento `object:text-changed:insert o delete`: se insertó o borró texto; eco de lo escrito y terminales. prioridad inicial: media alta, máxima en región viva asertiva.
- `TextAttributesChanged`, evento `object:text-attributes-changed`: cambiaron atributos de texto. prioridad inicial: normal.
- `TextCaretMoved`, evento `object:text-caret-moved`: se movió el cursor; detail1 es la posición nueva. prioridad inicial: normal.

## `org.a11y.atspi.Event.Window`

- `PropertyChange`, evento `window:property-change`: cambió una propiedad de la ventana. prioridad inicial: máxima.
- `Minimize`, evento `window:minimize`: se minimizó la ventana. prioridad inicial: máxima.
- `Maximize`, evento `window:maximize`: se maximizó la ventana. prioridad inicial: máxima.
- `Restore`, evento `window:restore`: se restauró la ventana. prioridad inicial: máxima.
- `Close`, evento `window:close`: se cerró la ventana. prioridad inicial: máxima.
- `Create`, evento `window:create`: se creó una ventana; dispara el armado del espejo. prioridad inicial: máxima.
- `Reparent`, evento `window:reparent`: cambió el padre de la ventana. prioridad inicial: máxima.
- `DesktopCreate`, evento `window:desktop-create`: se creó un escritorio. prioridad inicial: máxima.
- `DesktopDestroy`, evento `window:desktop-destroy`: se destruyó un escritorio. prioridad inicial: máxima.
- `Destroy`, evento `window:destroy`: se destruyó la ventana. prioridad inicial: máxima.
- `Activate`, evento `window:activate`: cambió la ventana activa; se anuncia y define el filtro de eventos. prioridad inicial: máxima.
- `Deactivate`, evento `window:deactivate`: la ventana dejó de estar activa. prioridad inicial: máxima.
- `Raise`, evento `window:raise`: la ventana pasó al frente. prioridad inicial: máxima.
- `Lower`, evento `window:lower`: la ventana pasó atrás. prioridad inicial: máxima.
- `Move`, evento `window:move`: se movió la ventana. prioridad inicial: máxima.
- `Resize`, evento `window:resize`: cambió el tamaño de la ventana. prioridad inicial: máxima.
- `Shade`, evento `window:shade`: se plegó la ventana. prioridad inicial: máxima.
- `uUshade`, evento `sin cadena confirmada`: el nombre está mal escrito en el xml oficial y ningún emisor del repositorio lo usa; aceptarlo sin depender de él. prioridad inicial: máxima.
- `Restyle`, evento `window:restyle`: cambió el estilo de la ventana. prioridad inicial: máxima.

BlindText descarta `DesktopCreate` y `DesktopDestroy` antes de la cola,
incluidos todos los repetidos. `libatspi` expone un solo escritorio
accesible por sesión. El lector sigue las ventanas por sus señales y
el ciclo de las aplicaciones por el registro. Una señal de ventana
sobre escritorios virtuales carece de datos para modificar ese árbol.
[Implementación de libatspi](https://gnome.pages.gitlab.gnome.org/at-spi2-core/coverage/atspi/atspi-registry.c.html).

## `org.a11y.atspi.Event.Mouse`

- `Abs`, evento `mouse:abs`: posición absoluta del mouse; no confiable en wayland. prioridad inicial: baja.
- `Rel`, evento `mouse:rel`: movimiento relativo del mouse; no confiable en wayland. prioridad inicial: baja.
- `Button`, evento `mouse:button`: botón del mouse. prioridad inicial: normal.

## `org.a11y.atspi.Event.Keyboard`

- `Modifiers`, evento `keyboard:modifiers`: cambiaron los modificadores. prioridad inicial: normal.

## `org.a11y.atspi.Event.Terminal`

- `LineChanged`, evento `terminal:line-changed`: cambió una línea de la terminal. prioridad inicial: normal.
- `ColumncountChanged`, evento `terminal:columncount-changed`: cambió el ancho de la terminal. prioridad inicial: baja.
- `LinecountChanged`, evento `terminal:linecount-changed`: cambió el alto de la terminal. prioridad inicial: baja.
- `ApplicationChanged`, evento `terminal:application-changed`: cambió la aplicación de la terminal. prioridad inicial: normal.
- `CharwidthChanged`, evento `terminal:charwidth-changed`: cambió el ancho de carácter. prioridad inicial: baja.

## `org.a11y.atspi.Event.Document`

- `LoadComplete`, evento `document:load-complete`: terminó de cargar la página; arranca el resumen o decir todo. prioridad inicial: normal.
- `Reload`, evento `document:reload`: se recargó el documento. prioridad inicial: normal.
- `LoadStopped`, evento `document:load-stopped`: se canceló la carga. prioridad inicial: normal.
- `ContentChanged`, evento `document:content-changed`: cambió el contenido del documento. prioridad inicial: baja.
- `AttributesChanged`, evento `document:attributes-changed`: cambiaron atributos del documento. prioridad inicial: normal.
- `PageChanged`, evento `document:page-changed`: cambió de página; se pueden descartar repetidos. prioridad inicial: normal.

## `org.a11y.atspi.Event.Focus`

- `Focus`, evento `focus:`: foco legado; usar `object:state-changed:focused`. prioridad inicial: alta.

