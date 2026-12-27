# Reserva de foco ante contrapresión de AT-SPI

Se descartan primero las señales de prioridad baja al quedar un
treintaidosavo del anillo libre. La mitad de esa reserva queda para las
señales protegidas, y el último ciento veintiochoavo, para el foco
moderno, el legado y los cambios de descendiente activo. En el canal
de 4096 ranuras eso deja reservas de 128, 64 y 32, respectivamente.
Las señales de registro, de caché y de ciclo de vida usan la reserva
protegida.

Las pérdidas viajan por otro anillo preasignado. Una secuencia común
permite aplicar cada aviso entre los mensajes que lo rodeaban, aunque
la tanda presente los eventos en orden de prioridad. Entre dos mensajes
admitidos se reúne la pérdida repetida de un emisor mientras su aviso
siga pendiente. El espejo de ese emisor marca sus datos para volver a
consultarlos y conserva las identidades de los objetos. Si el anillo de
avisos se agota o el origen no corresponde a una sola aplicación, se
publica una marca general.

Una ráfaga de focos puede agotar la reserva. En ese caso, tres ranuras
preasignadas permiten intercambiar la señal más reciente con el
consumidor sin esperar. Una señal posterior puede reemplazar a otra
que el consumidor todavía no retiró. La misma ruta conserva la
referencia si la señal traía más propiedades de las que caben en una
ranura.

El lector consulta GetState sin bloquear y solo anuncia la referencia
recuperada si el proveedor confirma que sigue enfocada y vigente. Un
foco posterior aceptado cancela la consulta. Cuando el emisor se cierra,
el receptor drena los últimos avisos y señales antes de reconectar.
[Prueba de la ráfaga](../mediciones/2026-11-30-contrapresion-atspi/README.md).
