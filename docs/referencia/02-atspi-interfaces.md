# referencia 02: interfaces de los objetos accesibles

fuente: `xml/*.xml` de at-spi2-core 2.62.0, commit `98a7248`. página generada desde esos archivos.

cada objeto accesible es una ruta dentro del proceso de la aplicación. un objeto implementa `Accessible` siempre y las demás interfaces según lo que sea: un campo de texto suma `Text` y `EditableText`, un deslizador suma `Value`. la lista sale de `GetInterfaces`, o del campo `as` de `Cache.GetItems`.

la marca camino rápido indica que ese dato se necesita en cada cambio de foco. esos datos nunca deben pedirse de a uno por el bus: salen del evento, del espejo local o de un pedido en lote.

las propiedades se leen con `org.freedesktop.DBus.Properties.Get` o `GetAll`. las señales de cambio de propiedad de esta familia no usan `PropertiesChanged`: llegan como eventos, en la referencia 03.

## `org.a11y.atspi.Accessible`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz; sube cuando agregan métodos.
- propiedad `Name`, tipo `s`, solo lectura: nombre accesible del objeto; es lo primero que se habla. camino rápido.
- propiedad `Description`, tipo `s`, solo lectura: descripción accesible; se habla después del nombre. camino rápido.
- propiedad `Parent`, tipo `(so)`, solo lectura: referencia al padre; sirve para anunciar ancestros nuevos. camino rápido.
- propiedad `ChildCount`, tipo `i`, solo lectura: cantidad de hijos; puede cambiar sin aviso en contenedores virtuales.
- propiedad `Locale`, tipo `s`, solo lectura: idioma del objeto; dispara el cambio automático de voz.
- propiedad `AccessibleId`, tipo `s`, solo lectura: identificador estable del objeto, útil para reglas por aplicación y pruebas.
- propiedad `HelpText`, tipo `s`, solo lectura: texto de ayuda del objeto; se ofrece en dónde estoy detallado.
- método `GetChildAtIndex`, entra index: `i`, sale `(so)`: devuelve un hijo por índice.
- método `GetChildren`, entra nada, sale `a(so)`: devuelve todos los hijos en una sola llamada; preferir a pedir uno por uno. camino rápido.
- método `GetIndexInParent`, entra nada, sale `i`: posición del objeto entre sus hermanos; base de 'tres de diez'. camino rápido.
- método `GetRelationSet`, entra nada, sale `a(ua(so))`: relaciones del objeto: etiquetado por, descrito por, controla, mensaje de error. camino rápido.
- método `GetRole`, entra nada, sale `u`: rol numérico; es el campo que define cómo se presenta el objeto. camino rápido.
- método `GetRoleName`, entra nada, sale `s`: rol como texto en inglés; solo para registros de diagnóstico.
- método `GetLocalizedRoleName`, entra nada, sale `s`: rol traducido por la aplicación; respaldo para `ATSPI_ROLE_EXTENDED`.
- método `GetState`, entra nada, sale `au`: conjunto de estados como dos enteros de 32 bits; el bit n es el estado de valor n. camino rápido.
- método `GetAttributes`, entra nada, sale `a{ss}`: atributos del objeto: `xml-roles`, `level`, `tag`, `live`, `posinset` y otros. camino rápido.
- método `GetApplication`, entra nada, sale `(so)`: referencia a la aplicación dueña del objeto.
- método `GetInterfaces`, entra nada, sale `as`: nombres de las interfaces que implementa; evita llamar a lo que no existe. camino rápido.

## `org.a11y.atspi.Action`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `NActions`, tipo `i`, solo lectura: cantidad de acciones disponibles.
- método `GetDescription`, entra index: `i`, sale `s`: descripción de una acción.
- método `GetName`, entra index: `i`, sale `s`: nombre interno de una acción, por ejemplo `click`.
- método `GetLocalizedName`, entra index: `i`, sale `s`: nombre traducido de una acción.
- método `GetKeyBinding`, entra index: `i`, sale `s`: atajo de una acción; se anuncia junto al objeto si el usuario lo pide.
- método `GetActions`, entra nada, sale `a(sss)`: todas las acciones con nombre, descripción y atajo; preferir esta llamada.
- método `DoAction`, entra index: `i`, sale `b`: ejecuta una acción por índice; es el clic sin mouse.

## `org.a11y.atspi.Application`

- propiedad `ToolkitName`, tipo `s`, solo lectura: nombre del toolkit, por ejemplo `Chromium`; elige el adaptador por toolkit.
- propiedad `Version`, tipo `s`, solo lectura: versión de la aplicación.
- propiedad `ToolkitVersion`, tipo `s`, solo lectura: versión del toolkit; permite corregir fallas por versión.
- propiedad `AtspiVersion`, tipo `s`, solo lectura: versión de at-spi que dice implementar.
- propiedad `InterfaceVersion`, tipo `u`, solo lectura: versión de la interfaz en esta aplicación.
- propiedad `Id`, tipo `i`, lectura y escritura: identificador de la aplicación en el registro.
- método `GetLocale`, entra lctype: `u`, sale `s`: idioma de la aplicación por categoría.
- método `GetApplicationBusAddress`, entra nada, sale `s`: dirección para conexión directa sin pasar por el bus; es el atajo de menor latencia. camino rápido.

## `org.a11y.atspi.Collection`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `GetMatches`, entra rule: `(aiia{ss}iaiiasib)`, sortby: `u`, count: `i`, traverse: `b`, sale `a(so)`: busca descendientes por estados, atributos, roles e interfaces; lo ejecuta la aplicación y evita recorrer objeto por objeto.
- método `GetMatchesTo`, entra currentObject: `o`, rule: `(aiia{ss}iaiiasib)`, sortby: `u`, tree: `u`, limit_scope: `b`, count: `i`, traverse: `b`, sale `a(so)`: igual que `GetMatches` pero hasta un objeto dado; sirve para ir al anterior.
- método `GetMatchesFrom`, entra currentObject: `o`, rule: `(aiia{ss}iaiiasib)`, sortby: `u`, tree: `u`, count: `i`, traverse: `b`, sale `a(so)`: igual que `GetMatches` pero desde un objeto dado; sirve para ir al siguiente.
- método `GetActiveDescendant`, entra nada, sale `(so)`: descendiente activo del contenedor.

## `org.a11y.atspi.Component`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `Contains`, entra x: `i`, y: `i`, coord_type: `u`, sale `b`: indica si un punto cae dentro del objeto.
- método `GetAccessibleAtPoint`, entra x: `i`, y: `i`, coord_type: `u`, sale `(so)`: objeto en un punto; base de la revisión con mouse.
- método `GetExtents`, entra coord_type: `u`, sale `(iiii)`: posición y tamaño; en wayland usar coordenadas de ventana, no de pantalla.
- método `GetPosition`, entra coord_type: `u`, sale x: `i`, y: `i`: posición del objeto.
- método `GetSize`, entra nada, sale width: `i`, height: `i`: tamaño del objeto.
- método `GetLayer`, entra nada, sale `u`: capa del objeto.
- método `GetMDIZOrder`, entra nada, sale `n`: orden de apilado.
- método `GrabFocus`, entra nada, sale `b`: mueve el foco al objeto.
- método `GetAlpha`, entra nada, sale `d`: opacidad del objeto.
- método `SetExtents`, entra x: `i`, y: `i`, width: `i`, height: `i`, coord_type: `u`, sale `b`: cambia posición y tamaño.
- método `SetPosition`, entra x: `i`, y: `i`, coord_type: `u`, sale `b`: cambia la posición.
- método `SetSize`, entra width: `i`, height: `i`, sale `b`: cambia el tamaño.
- método `ScrollTo`, entra type: `u`, sale `b`: desplaza hasta que el objeto quede visible.
- método `ScrollToPoint`, entra coord_type: `u`, x: `i`, y: `i`, sale `b`: desplaza hasta un punto.

## `org.a11y.atspi.Document`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `CurrentPageNumber`, tipo `i`, solo lectura: página actual del documento.
- propiedad `PageCount`, tipo `i`, solo lectura: cantidad de páginas.
- método `GetLocale`, entra nada, sale `s`: idioma del documento.
- método `GetAttributeValue`, entra attributename: `s`, sale `s`: valor de un atributo del documento, por ejemplo `DocURL`.
- método `GetAttributes`, entra nada, sale `a{ss}`: todos los atributos del documento.
- método `GetTextSelections`, entra nada, sale selections: `a((so)i(so)ib)`: selecciones de texto que cruzan varios objetos; clave en web.
- método `SetTextSelections`, entra selections: `a((so)i(so)ib)`, sale `b`: fija selecciones que cruzan varios objetos.

## `org.a11y.atspi.EditableText`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `SetTextContents`, entra newContents: `s`, sale `b`: reemplaza todo el texto.
- método `InsertText`, entra position: `i`, text: `s`, length: `i`, sale `b`: inserta texto en una posición.
- método `CopyText`, entra startPos: `i`, endPos: `i`, sale nada: copia un rango.
- método `CutText`, entra startPos: `i`, endPos: `i`, sale `b`: corta un rango.
- método `DeleteText`, entra startPos: `i`, endPos: `i`, sale `b`: borra un rango.
- método `PasteText`, entra position: `i`, sale `b`: pega en una posición.

## `org.a11y.atspi.Hyperlink`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `NAnchors`, tipo `n`, solo lectura: cantidad de anclas del enlace.
- propiedad `StartIndex`, tipo `i`, solo lectura: inicio del enlace en el texto del padre.
- propiedad `EndIndex`, tipo `i`, solo lectura: fin del enlace en el texto del padre.
- método `GetObject`, entra i: `i`, sale `(so)`: objeto de un ancla.
- método `GetURI`, entra i: `i`, sale `s`: dirección del enlace; distingue visitado, externo y misma página.
- método `IsValid`, entra nada, sale `b`: indica si el enlace sigue siendo válido.

## `org.a11y.atspi.Hypertext`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `GetNLinks`, entra nada, sale `i`: cantidad de enlaces en el texto.
- método `GetLink`, entra linkIndex: `i`, sale `(so)`: enlace por índice.
- método `GetLinkIndex`, entra characterIndex: `i`, sale `i`: enlace en una posición de carácter; en web une texto con objetos incrustados.

## `org.a11y.atspi.Image`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `ImageDescription`, tipo `s`, solo lectura: texto alternativo de la imagen.
- propiedad `ImageLocale`, tipo `s`, solo lectura: idioma de la descripción.
- método `GetImageExtents`, entra coordType: `u`, sale `(iiii)`: posición y tamaño de la imagen.
- método `GetImagePosition`, entra coordType: `u`, sale x: `i`, y: `i`: posición de la imagen.
- método `GetImageSize`, entra nada, sale width: `i`, height: `i`: tamaño de la imagen.

## `org.a11y.atspi.Selection`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `NSelectedChildren`, tipo `i`, solo lectura: cantidad de hijos seleccionados.
- método `GetSelectedChild`, entra selectedChildIndex: `i`, sale `(so)`: hijo seleccionado por índice dentro de la selección.
- método `SelectChild`, entra childIndex: `i`, sale `b`: selecciona un hijo.
- método `DeselectSelectedChild`, entra selectedChildIndex: `i`, sale `b`: quita de la selección por índice dentro de la selección.
- método `IsChildSelected`, entra childIndex: `i`, sale `b`: indica si un hijo está seleccionado.
- método `SelectAll`, entra nada, sale `b`: selecciona todo.
- método `ClearSelection`, entra nada, sale `b`: limpia la selección.
- método `DeselectChild`, entra childIndex: `i`, sale `b`: quita de la selección por índice de hijo.

## `org.a11y.atspi.Table`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `NRows`, tipo `i`, solo lectura: cantidad de filas.
- propiedad `NColumns`, tipo `i`, solo lectura: cantidad de columnas.
- propiedad `Caption`, tipo `(so)`, solo lectura: leyenda de la tabla.
- propiedad `Summary`, tipo `(so)`, solo lectura: resumen de la tabla.
- propiedad `NSelectedRows`, tipo `i`, solo lectura: cantidad de filas seleccionadas.
- propiedad `NSelectedColumns`, tipo `i`, solo lectura: cantidad de columnas seleccionadas.
- método `GetAccessibleAt`, entra row: `i`, column: `i`, sale `(so)`: celda por fila y columna.
- método `GetIndexAt`, entra row: `i`, column: `i`, sale `i`: índice de hijo de una celda.
- método `GetRowAtIndex`, entra index: `i`, sale `i`: fila de un índice de hijo.
- método `GetColumnAtIndex`, entra index: `i`, sale `i`: columna de un índice de hijo.
- método `GetRowDescription`, entra row: `i`, sale `s`: descripción de una fila.
- método `GetColumnDescription`, entra column: `i`, sale `s`: descripción de una columna.
- método `GetRowExtentAt`, entra row: `i`, column: `i`, sale `i`: filas que ocupa una celda.
- método `GetColumnExtentAt`, entra row: `i`, column: `i`, sale `i`: columnas que ocupa una celda.
- método `GetRowHeader`, entra row: `i`, sale `(so)`: encabezado de una fila.
- método `GetColumnHeader`, entra column: `i`, sale `(so)`: encabezado de una columna.
- método `GetSelectedRows`, entra nada, sale `ai`: filas seleccionadas.
- método `GetSelectedColumns`, entra nada, sale `ai`: columnas seleccionadas.
- método `IsRowSelected`, entra row: `i`, sale `b`: indica si una fila está seleccionada.
- método `IsColumnSelected`, entra column: `i`, sale `b`: indica si una columna está seleccionada.
- método `IsSelected`, entra row: `i`, column: `i`, sale `b`: indica si una celda está seleccionada.
- método `AddRowSelection`, entra row: `i`, sale `b`: agrega una fila a la selección.
- método `AddColumnSelection`, entra column: `i`, sale `b`: agrega una columna a la selección.
- método `RemoveRowSelection`, entra row: `i`, sale `b`: quita una fila de la selección.
- método `RemoveColumnSelection`, entra column: `i`, sale `b`: quita una columna de la selección.
- método `GetRowColumnExtentsAtIndex`, entra index: `i`, sale `b`, row: `i`, col: `i`, row_extents: `i`, col_extents: `i`, is_selected: `b`: fila, columna, extensión y selección de una sola vez; preferir a varias llamadas.

## `org.a11y.atspi.TableCell`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `ColumnSpan`, tipo `i`, solo lectura: columnas que ocupa la celda.
- propiedad `Position`, tipo `(ii)`, solo lectura: fila y columna de la celda.
- propiedad `RowSpan`, tipo `i`, solo lectura: filas que ocupa la celda.
- propiedad `Table`, tipo `(so)`, solo lectura: tabla dueña de la celda.
- método `GetRowColumnSpan`, entra nada, sale `b`, row: `i`, col: `i`, row_extents: `i`, col_extents: `i`: posición y extensión de una sola vez.
- método `GetColumnHeaderCells`, entra nada, sale `a(so)`: celdas de encabezado de columna; se leen al cambiar de columna.
- método `GetRowHeaderCells`, entra nada, sale `a(so)`: celdas de encabezado de fila; se leen al cambiar de fila.

## `org.a11y.atspi.Text`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `CharacterCount`, tipo `i`, solo lectura: cantidad de caracteres. camino rápido.
- propiedad `CaretOffset`, tipo `i`, solo lectura: posición del cursor. camino rápido.
- método `GetStringAtOffset`, entra offset: `i`, granularity: `u`, sale `s`, startOffset: `i`, endOffset: `i`: carácter, palabra, oración, línea o párrafo en una posición; es la llamada moderna. camino rápido.
- método `GetText`, entra startOffset: `i`, endOffset: `i`, sale `s`: texto entre dos posiciones.
- método `SetCaretOffset`, entra offset: `i`, sale `b`: mueve el cursor; base de la navegación con cursor en documentos.
- método `GetTextBeforeOffset`, entra offset: `i`, type: `u`, sale `s`, startOffset: `i`, endOffset: `i`: forma vieja de pedir la unidad anterior; solo como respaldo.
- método `GetTextAtOffset`, entra offset: `i`, type: `u`, sale `s`, startOffset: `i`, endOffset: `i`: forma vieja de pedir la unidad actual; solo como respaldo.
- método `GetTextAfterOffset`, entra offset: `i`, type: `u`, sale `s`, startOffset: `i`, endOffset: `i`: forma vieja de pedir la unidad siguiente; solo como respaldo.
- método `GetCharacterAtOffset`, entra offset: `i`, sale `i`: carácter en una posición.
- método `GetAttributeValue`, entra offset: `i`, attributeName: `s`, sale `s`: valor de un atributo de texto en una posición.
- método `GetAttributes`, entra offset: `i`, sale `a{ss}`, startOffset: `i`, endOffset: `i`: atributos de texto en una posición y su rango.
- método `GetDefaultAttributes`, entra nada, sale `a{ss}`: atributos por defecto del texto.
- método `GetCharacterExtents`, entra offset: `i`, coordType: `u`, sale x: `i`, y: `i`, width: `i`, height: `i`: caja de un carácter.
- método `GetOffsetAtPoint`, entra x: `i`, y: `i`, coordType: `u`, sale `i`: posición de texto en un punto.
- método `GetNSelections`, entra nada, sale `i`: cantidad de selecciones.
- método `GetSelection`, entra selectionNum: `i`, sale startOffset: `i`, endOffset: `i`: rango de una selección.
- método `AddSelection`, entra startOffset: `i`, endOffset: `i`, sale `b`: agrega una selección.
- método `RemoveSelection`, entra selectionNum: `i`, sale `b`: quita una selección.
- método `SetSelection`, entra selectionNum: `i`, startOffset: `i`, endOffset: `i`, sale `b`: cambia una selección.
- método `GetRangeExtents`, entra startOffset: `i`, endOffset: `i`, coordType: `u`, sale x: `i`, y: `i`, width: `i`, height: `i`: caja de un rango.
- método `GetBoundedRanges`, entra x: `i`, y: `i`, width: `i`, height: `i`, coordType: `u`, xClipType: `u`, yClipType: `u`, sale `a(iisv)`: texto dentro de un rectángulo; base de la revisión plana.
- método `GetAttributeRun`, entra offset: `i`, includeDefaults: `b`, sale `a{ss}`, startOffset: `i`, endOffset: `i`: atributos en una posición, con los valores por defecto si se piden.
- método `GetDefaultAttributeSet`, entra nada, sale `a{ss}`: conjunto de atributos por defecto.
- método `ScrollSubstringTo`, entra startOffset: `i`, endOffset: `i`, type: `u`, sale `b`: desplaza hasta mostrar un rango.
- método `ScrollSubstringToPoint`, entra startOffset: `i`, endOffset: `i`, coordType: `u`, x: `i`, y: `i`, sale `b`: desplaza un rango hasta un punto.

## `org.a11y.atspi.Value`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- propiedad `MinimumValue`, tipo `d`, solo lectura: valor mínimo.
- propiedad `MaximumValue`, tipo `d`, solo lectura: valor máximo.
- propiedad `MinimumIncrement`, tipo `d`, solo lectura: paso mínimo.
- propiedad `CurrentValue`, tipo `d`, lectura y escritura: valor actual; se escribe para mover deslizadores. camino rápido.
- propiedad `Text`, tipo `s`, solo lectura: valor como texto para hablar. camino rápido.

## forma de la regla de `Collection`

tipo `(aiia{ss}iaiiasib)`, en este orden:

- `ai`: estados como conjunto de bits.
- `i`: tipo de coincidencia para estados.
- `a{ss}`: atributos.
- `i`: tipo de coincidencia para atributos.
- `ai`: roles como conjunto de bits.
- `i`: tipo de coincidencia para roles.
- `as`: interfaces por nombre.
- `i`: tipo de coincidencia para interfaces.
- `b`: invertir la regla.

roles y estados se codifican como conjunto de bits en enteros de 32 bits: el valor n prende el bit n, y el primer entero guarda los bits 0 a 31. los tipos de coincidencia son los de `AtspiCollectionMatchType`, en la referencia 04.
