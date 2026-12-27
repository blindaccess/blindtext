# Cambios de ficha y metadatos de tabla

En GNOME Wayland sobre Debian, el botón GTK3 sostuvo el foco mientras
cambiaron su nombre, descripción, rol y padre accesible. La bitácora
registró «Nombre nuevo», «Descripción nueva», «botón de alternancia»
y «En Grupo alternativo, panel». El sumidero de PipeWire registró audio
tras los cuatro cambios. Los cambios de nombre y descripción del otro
botón quedaron en silencio. Registros de GTK3.

El cambio de rol llegó con el número 61 de ATK. Para anunciar el
rol correcto, el lector marcó obsoleto el dato y obtuvo el rol
mediante `Accessible.GetRole`. El cambio de padre actualizó el
contexto y dejó el índice pendiente de refresco.
[Decisión 0085](../../decisiones/0085-cambios-de-la-ficha-en-foco.md).

El `Gtk.TreeView` de prueba dejó su título de tabla sin cambio al
llamar a `Atk.Table.set_caption`. Se probó por separado con un
proveedor de AT-SPI en D-Bus aislado. El lector dijo seis cambios
en la tabla enfocada, con cuatro consultas individuales de
`Accessible.Name`. El título emitido desde fuera del foco y
la variante entera quedaron en silencio.
Banco de tabla.

La prueba anterior cubre el [valor del control enfocado](../2026-11-30-valor-del-control/README.md).
Las dos tandas cubren nombre, descripción, rol, valor, padre y tabla
de f18.001. La cola conserva el último evento para el mismo objeto y
propiedad.
