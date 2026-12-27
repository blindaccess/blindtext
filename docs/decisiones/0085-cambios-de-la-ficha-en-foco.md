# Cambios de la ficha del objeto enfocado

El lazo contrasta el nombre, la descripción, el rol y el padre con la
última ficha presentada. Cada tanda conserva el último evento de la
misma propiedad. El lector dice los datos cambiados del foco vigente
después de su anuncio inicial. Los demás objetos actualizan el espejo.

El número de rol de una señal puede pertenecer a ATK. El espejo marca
viejo el rol y el lote pide `Accessible.GetRole` para recibir la
numeración AT-SPI. Cuando el padre cambia, el índice en el padre debe
volver a consultarse. El lote reutiliza la selección de consulta de
cada toolkit. [Puente ATK](https://gnome.pages.gitlab.gnome.org/at-spi2-core/coverage/atk-adaptor/event.c.html).

Los cambios de título, resumen, cabeceras y descripciones de tabla
marcan obsoletos los metadatos `Table`. La ficha de `Cache.GetItems`
carece de esos metadatos. En la tabla que controla el foco se dice el
texto de la señal o se consulta el nombre del objeto que indica. El
pedido es individual, cancelable y solo se usa mientras la tabla
conserva el foco. Se conservan por separado los seis campos pendientes
y se omiten los valores repetidos de cada campo.
