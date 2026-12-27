# 0098. Avisos de edición cuando Qt informa contenido ambiguo

En QTextEdit, el puente AT-SPI de Qt notificó con un espacio la
eliminación de una letra. Al pegar una letra, publicó la sustitución
del párrafo y entregó la línea con un separador de párrafo al final.

El lector conserva la confirmación de la tecla con el cambio AT-SPI
del objeto enfocado. Si la aplicación declaró Qt y el contenido tiene
una de esas formas, anuncia la operación con el mensaje genérico
vigente. Una eliminación real de espacios en ese proveedor también
recibe el aviso genérico.

La comprobación usa la etiqueta registrada al incorporar la aplicación.
No agrega consultas ni reservas en el lazo. El resto de los eventos
conserva el texto publicado. Para revertir la decisión se retira el
filtro del contenido de edición.
