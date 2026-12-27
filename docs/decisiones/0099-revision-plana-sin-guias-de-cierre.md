# 0099. Revisión plana sin comentarios de cierre

Fecha: 2026-12-06. Estado: vigente.

El usuario prohibió escribir comentarios en el código. El detector del
estándar exige guías en los cierres de bloques de más de diez líneas.
Para incorporar la consulta visible de `f20.011` se registran excepciones
explícitas de `guia_cierre` para los símbolos alcanzados por la tanda.
Las guías preexistentes se conservan. Rigen los topes de archivo,
función y complejidad, junto con el glosario, la duplicación, la
arquitectura y las pruebas de comportamiento.

En el servicio del espejo, cada recorrido consulta de nuevo la caja del
componente y sus rangos. Si el proveedor carece de rangos acotados, el
servicio obtiene el desplazamiento inicial por punto y avanza sobre las
líneas con su franja vertical. Un rango vacío se conserva sin franja.
El plazo total y los topes de fragmentos y texto acotan las respuestas
del proveedor. La agrupación de objetos y las coordenadas horizontales
se verifican con sus consumidores.

El lector inicia la consulta al pulsar la tecla del lector con R.
Conserva los fragmentos de ese objeto en una vista de revisión
independiente del foco. La tecla del lector con Fin vuelve a leer
el primer renglón de esa vista. Volver a pulsar la tecla del lector
con R, cerrar el lector o perder el bus descarta la consulta y la
vista. Los campos de contraseña se excluyen al abrirla. Los
resultados parciales se anuncian como tales.

El trinquete registra las guías de cierre omitidas en este
recorrido. Para revertir el consumidor, se pueden retirar los
atajos y el estado de revisión del lazo y volver a cotejar el
trinquete con el servicio por objeto.

Chromium 156 perdió texto visible en el rango acotado de un editor
desplazable. Para proveedores etiquetados Chromium, el servicio parte
de los rangos de línea y subdivide por cajas cuando un rango cruza el
borde horizontal. Conserva los intervalos contiguos en orden lógico,
con la misma franja vertical, y el lector dice todos los del primer
renglón. Las consultas conservan el plazo y el tope de fragmentos.
Para revertir esta ruta, se puede restablecer la consulta acotada de
Chromium y retirar la subdivisión y sus excepciones de cierre.

Los cambios de caja y contenido visible marcan obsoleta la revisión
cuando los emite el objeto revisado. La tanda conserva la prioridad
baja y agrupa los avisos repetidos de cada objeto y tipo. Una revisión
abierta conserva su objeto al cambiar el foco. Si la consulta ya
terminó, se renueva al pedir el renglón. Si sigue en curso, se vuelve
a consultar dentro de su plazo original.

Desde la primera tanda de `f20.039`, la ranura del espejo guarda la
caja en coordenadas de ventana. La revisión pide `Component.GetExtents`
cuando falta la caja o vence por un cambio de límites, un cambio de
padre o una pérdida de eventos. La consulta lleva el identificador del
objeto y la revisión de su geometría. Si llega tarde, una respuesta
de esa consulta queda descartada y se pide la caja vigente dentro del
plazo original. El contenido visible sigue los mismos recortes.

La revisión de ventana toma del espejo los objetos de texto visibles
del marco o diálogo del foco. Cada fragmento conserva el objeto y el
desplazamiento de origen. Los tramos de una misma altura se ordenan
horizontalmente y el cursor empieza en el objeto desde el que se abrió
la vista. Las teclas de navegación leen las filas en memoria. Al cambiar
el texto, la visibilidad o la caja de un objeto, la renovación conserva
los tramos vigentes de los demás. El tope de objetos y el plazo común
acotan la consulta y la vista anuncia un resultado parcial si no termina.
