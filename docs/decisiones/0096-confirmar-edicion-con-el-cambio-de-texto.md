# 0096: anunciar borrado, corte y pegado al confirmar el cambio

Al escribir sobre el texto seleccionado de la barra de Chromium,
el proveedor emite primero una eliminación y después la inserción.
El lector decía la dirección anterior como un borrado y podía cortar
el eco inmediato de la primera letra.

BlindText coteja las pulsaciones de Retroceso, Suprimir, Control+X
y Control+V con el cambio AT-SPI del mismo campo enfocado. Solo
anuncia el texto recibido de una pulsación reciente. Al pegar sobre
una selección espera la inserción. Excluye los eventos de sistema
marcados `:system`, los campos de contraseña y los cambios de otros
objetos. Confirma el corte y el pegado sin consultar el portapapeles.
Confirmar una copia requiere observar la operación de copia, que por
sí sola no mueve ni escribe el texto.

Las colas se reservan al arrancar y se vacían al perder el foco.
El anuncio de edición reemplaza el cambio de selección que provocó
esa misma operación.
