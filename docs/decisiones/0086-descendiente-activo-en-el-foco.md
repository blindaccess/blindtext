# Descendiente activo y foco de lectura

Un contenedor que tiene el foco, o que contiene al objeto con foco,
puede mover el foco de lectura a su descendiente activo. Los siguientes
descendientes del mismo contenedor se aceptan hasta que cambie el foco
real, caiga el bus o se desactive la ventana. Una señal con referencia
nula devuelve el foco de lectura al contenedor.

En GTK3 una celda puede perder el foco antes de la señal de la siguiente.
Si el contenedor sigue enfocado y el espejo confirma que es el mismo
objeto o un padre del objeto de lectura, el relevo sigue autorizado.
El árbol y los estados se leen del espejo sin esperar una respuesta del bus.

La referencia tiene la forma `(so)` y pertenece al mismo bus que el
contenedor. Un emisor que está fuera del foco de lectura, una referencia
a otro bus y una referencia mal formada quedan fuera del anuncio.
El descendiente pasa por el mismo camino de voz y de consulta
asíncrona que un foco real. La tanda conserva el último evento de
descendiente del contenedor.
