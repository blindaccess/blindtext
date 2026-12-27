# Propiedad, maximización y cierre de ventana

Un proveedor de ensayo publicó las señales AT-SPI en D-Bus privado de
Debian. Solo las emitió después de recibir la suscripción correspondiente
y preparar el espejo del lector. La prueba usó el comando de diagnóstico
del árbol, con salida JSON y dos segundos de recepción.

- `PropertyChange` dejó en el espejo el último nombre de la ventana.
- `Maximize` quitó el estado minimizado del marco después de `Minimize`.
- `Close` marcó el objeto de la ventana como destruido.

La prueba de la cola comprobó la prioridad máxima y el descarte de repetidos
dentro de una tanda. Cambiar la ventana, el remitente o el tipo conserva
ambos eventos. Las tres señales pasaron por el bus. En la corrida de
maximización quedaron en tandas distintas.

- [Banco](espejo.py)
- Traza de Debian
- Evidencia Linux

## Cambio de padre y atributos de documento

El proveedor cambió el padre de la ventana a otro contenedor de la misma
aplicación. El diagnóstico mostró el identificador del padre nuevo y la
prueba del espejo comprobó que el índice quedó pendiente de consulta.

Para el documento se cargaron primero sus atributos con `GetAttributes`.
El proveedor envió `Document.AttributesChanged` y el diagnóstico mostró los
atributos pendientes. La prueba del espejo verificó que se conservaron
el nombre y los atributos de los otros objetos.

- Traza del cambio de padre y atributos
- Evidencia Linux

## Cambio de estilo

El proveedor cargó los atributos de la ventana, emitió dos señales
`Window.Restyle` por el bus privado y comprobó el nombre conservado y
los atributos pendientes de consulta en el diagnóstico. La prueba de
cola cubrió la unión de señales de la misma ventana cuando caen en una
misma tanda.

- Traza de Restyle
- Evidencia Linux

## Recarga y cambios del documento

El banco publicó dos señales de cada tipo en el bus de accesibilidad.
`Document.ContentChanged` dejó el recuento de hijos pendiente y conservó
los atributos ya consultados. `Document.Reload` dejó pendiente la ficha
del documento, además de los atributos y las relaciones.

Con un documento y una raíz en estado ocupado, `Document.LoadStopped`
y `Document.LoadComplete` quitaron ese estado del documento emisor.
La cola une repetidos del mismo objeto, remitente, tipo y detalle.
La prioridad es baja para los cambios de contenido y normal para los
avisos de carga. El aviso con el título del documento se verificó en
[f18.051](../2026-12-02-carga-documento/README.md). El resumen detallado
de la página sigue en f21.034.

- Traza D-Bus
- Evidencia Linux de las ocho compuertas

## Señales de escritorio

El proveedor de Debian emitió dos veces `DesktopCreate` y
`DesktopDestroy` por el bus privado. También emitió `Minimize`.
El diagnóstico registró una sola actualización y el marco quedó
minimizado. La prueba de la cola comprobó que 200 señales de
escritorio repetidas dejan pasar intacto el aviso de minimización.

Traza.
Evidencia Linux.

## Movimiento y redimensionado

En Debian, `Window.Move` y `Window.Resize` dejaron pendiente la
geometría del marco emisor. El diagnóstico conservó el nombre del
marco y la geometría de los demás objetos. La prueba de cola
comprobó la prioridad máxima y la unión de repetidos del mismo
objeto, emisor y tipo.

Traza.
Evidencia Linux.

## Cajas de texto y plegado

El banco de Debian verificó la invalidación de geometría para
`Object.TextBoundsChanged` y `Window.Shade`. El primero afecta
al campo de texto emisor. El segundo afecta al marco y conserva
su estado de minimización. La prueba de cola comprobó la
agrupación por objeto, emisor y tipo.

Traza.
Evidencia Linux.

## Geometría de terminal

En Debian, un proveedor AT-SPI en D-Bus privado emitió
`Terminal.ColumncountChanged`, `Terminal.LinecountChanged` y
`Terminal.CharwidthChanged`. El diagnóstico marcó pendiente la
geometría de la terminal y conservó la del marco.
La prueba de la cola comprobó la prioridad baja, la unión de
repetidos y la separación por emisor, objeto y tipo.

Traza.
Evidencia Linux.

## Paso al frente, paso atrás y desplegado

El 2026-12-15 el lector se suscribió a `window:raise`, `window:lower` y
`window:unshade`. Las tres señales dejan pendiente la geometría de la
ventana, porque cambian lo que la ventana tapa y lo que muestra. Antes
de este cambio el proveedor informaba `falta suscripción`, porque el
lector no las pedía.

El proveedor emitió dos `Window.Raise`, dos `Window.Lower` y dos
`Window.uUshade`, con la grafía errónea del XML oficial, en tres
corridas por el bus privado. En cada corrida el espejo contó dos
objetos desactualizados y la ventana quedó con la geometría
pendiente. La prueba de la cola comprueba la prioridad máxima y la
unión de repetidos de las tres señales.

El banco se adaptó a los nombres en inglés de la aplicación falsa.
Todo objeto cargado del caché ya espera su geometría, así que la
comprobación exige ahora el emisor y los dos avisos. Pasaron los 21
casos del banco.

- Traza
