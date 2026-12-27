# 0093: cotejar la inserción y la tecla del eco confirmado

Completa las decisiones 0055 y 0091. El lector recibe las teclas y las
inserciones mediante conexiones distintas. Atiende AT-SPI antes de drenar
el teclado, así que puede recibir una inserción antes de tener la tecla.
Confirmar siempre la primera tecla pendiente también desplaza el eco
cuando se perdió una inserción intermedia.

El eco confirmado conserva ambas secuencias hasta reunir las dos señales.
Cuando el proveedor envía el carácter insertado, busca una tecla que
coincida y descarta las anteriores que quedaron sin confirmar. Para una
inserción de un carácter que llega sin texto, conserva el orden de
llegada de las teclas. Se descartan eventos que llevan más de un segundo
y coincidencias del campo anterior. Un cuadro de contraseña se excluye
al recibir la tecla, al guardar la inserción y antes de anunciar.

Chromium 156 entrega el carácter en `TextChanged:insert` y usa la misma
ruta AT-SPI que el foco. Un reemplazo de varios caracteres se conserva
como operación del proveedor y no consume el eco de la siguiente tecla.
Las dos colas se reservan al crear el lazo. El camino sin coincidencias
pendientes sale sin consultar el reloj ni el espejo.
