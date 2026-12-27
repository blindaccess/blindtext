# Fuentes relacionadas en el anuncio de foco

El primer anuncio conserva el recorrido del espejo
y sale antes de comenzar el lote de foco. El lote
ya pide GetRelationSet cuando el dato falta o queda
obsoleto. La continuación selecciona la etiqueta
si el nombre propio está vacío, la descripción si
falta una propia, y el mensaje de error si el
objeto tiene estado de entrada inválida.

El origen queda ligado al foco y al identificador
del espejo. Un cambio de foco cancela los pedidos
pendientes. Se usan primero los nombres frescos del
espejo y, para los que faltan, hasta tres consultas
individuales Accessible.Name por Properties.Get.
Este recorrido también usa la consulta individual
con Qt. Los tres pedidos se reservan al arrancar
el lazo y se reutilizan. La continuación espera
hasta 50 ms adicionales y conserva los datos que
llegaron a tiempo.

Si el nombre o la descripción propia están
disponibles al emitir la continuación, tienen
prioridad. Se omite la descripción relacionada
que repite el nombre y el error que repite el
nombre o la descripción.

Los códigos del conjunto de relaciones se
conservan en el espejo. Esta decisión cubre las
fuentes habladas durante el foco. La invalidación
posterior al anuncio, la posición en grupos, los
árboles lógicos y Decir todo se verifican aparte.
