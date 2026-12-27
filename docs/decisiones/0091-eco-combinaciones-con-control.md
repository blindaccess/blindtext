# 0091: el eco excluye combinaciones con Control

Actualiza la decisión 0055. Al usar Control+L en Chromium, el evento
de teclado aporta la letra `l` aunque el navegador use la combinación
para seleccionar la dirección. En el modo confirmado, esa letra quedaba
en la cola y la primera inserción confirmaba una tecla que no había
escrito texto. La prueba con `xyz` registró primero `l` y después
solo `x` e `y`.

El eco filtra las combinaciones con Control al recibir la tecla. El filtro
rige en los modos inmediato y confirmado, y deja operar el corte desde
el hilo de entrada. La marca de Control usa la misma máscara que la
navegación del cursor.

El lazo omite también el eco de una tecla cuando esa pulsación ejecuta
un comando del lector. Por ejemplo, Insert+Q corta la voz y cierra
el lector sin añadir el carácter `q` a la salida del modo inmediato.
