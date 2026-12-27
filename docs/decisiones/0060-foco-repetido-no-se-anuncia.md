# 0060: el foco que vuelve al mismo objeto de la misma ventana no se anuncia

## contexto

al abrirse una ventana, el compositor entrega focos de su propio marco («Main stage») en el medio de la activación, y el foco real vuelve al mismo objeto que ya se anunció. el usuario oía la misma frase dos veces: «Texto de prueba, ventana. texto» y, un instante después, otra vez lo mismo. lo detectó la prueba de punta a punta, que compara la secuencia de lo dicho contra `docs/pruebas/extremo-a-extremo-lector.esperado` sin normalizar.

evidencia (2026-11-20, vm, `BLINDTEXT_DIAG_EVENTOS`): dos `object:state-changed:focused` sobre la misma ruta del campo, con un foco intermedio en el marco del compositor; el anuncio del marco reemplazaba la memoria del último anuncio y el foco de vuelta no la encontraba.

## decisión

- el lazo recuerda el último anuncio de foco como el par (ventana, objeto).
- un foco que llega al mismo objeto de la misma ventana que el último anuncio no se dice: se descarta entero, sin cortar la voz ni tocar el lote en curso. al descartarlo se cancela el aviso pendiente de la ventana activada: el foco llegó, aunque sea repetido, y la ventana ya se dijo con él.
- el foco tardío de una ventana que ya se dijo como ancestro del último anuncio tampoco se dice: la frase del hijo ya la nombró y repetirla suena a una ventana nueva.
- el aviso de ventana activada no se arma si la ventana ya es la del último anuncio: la activación que llega después del foco no tiene nada nuevo que decir.
- un foco en una ventana no reemplaza la cadena recordada de ancestros: la ventana sola no dice dónde está el usuario adentro y guardarla haría que el próximo foco real repita la ventana. por eso el foco del marco del compositor, que llega en el medio, tampoco ensucia el anuncio siguiente.
- solo cuentan como último anuncio los objetos que no son ventanas: los focos que caen en una ventana (el marco del compositor, por ejemplo) ni reemplazan ni borran la memoria. así el foco que vuelve encuentra su anuncio intacto.
- el anuncio se olvida —y con él la cadena de ancestros recordada— cuando el usuario pudo irse a otra parte y volver: la ventana del anuncio se desactivó y se vuelve a activar, o se activa otra ventana. así, al volver al mismo campo después de un alt+tab, el foco se anuncia de nuevo con su ventana, y el lector no queda mudo.
- ese olvido no cuenta dentro del relevo de activación del compositor: al abrir una ventana, mutter activa el marco del escritorio, desactiva la ventana nueva y la vuelve a activar en catorce milisegundos (medido en la vm), y un cambio así de corto es el mismo movimiento, no una decisión del usuario. el plazo del relevo es de 150 ms, el mismo de la ventana sin foco, y se mide con las horas de recepción del bus: no agrega esperas ni sondeos.
- el plazo no cambia: sigue sin haber esperas nuevas en el camino rápido y la memoria son dos identificadores fijos, un instante y una ventana desactivada, sin reservas.

## consecuencias

- la frase de la ventana se oye una vez por activación, venga el foco por el evento que venga.
- si el usuario vuelve al mismo objeto después de que se anunció otro objeto (otra ventana, otra fila), el foco es nuevo y se dice: la memoria se compara contra el último anuncio, no contra el historial.
- la prueba de punta a punta vuelve a ser estricta y el esperado queda con un solo anuncio y con la posición real de la lista («uno de tres»).
- volver a la misma ventana después de desactivarla se anuncia; el foco repetido del marco del compositor, que no desactiva la ventana del anuncio, sigue sin repetirse. las dos reglas puras están en `dominio::olvida_anuncio` y `dominio::repite_foco`, con pruebas.
- qué se pierde: si una aplicación no avisa su desactivación y se vuelve a ella en menos del relevo, el foco repetido se sigue tomando como el mismo anuncio. no se probó en un escritorio real con alt+tab, solo en la vm con las secuencias de eventos capturadas.
