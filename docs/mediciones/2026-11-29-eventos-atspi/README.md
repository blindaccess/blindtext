# Cambios de atributos, modelo y tabla por AT-SPI

Se usó el diagnóstico de árbol en Debian y un proveedor AT-SPI en un bus
D-Bus privado. El proveedor entregó inicialmente el atributo `class=antes`.
Emitió cuatro cambios de clase para el mismo objeto y ofreció `class=después`.

Con un foco, la ficha quedó con atributos pendientes. Al repetir el foco, el
lector pidió el valor actualizado una vez y limpió la marca. La prueba unitaria
comprobó que el último cambio del atributo sustituye al anterior en cola y que
un atributo con otro nombre conserva su propio evento. Acredita f18.011.

Acredita f18.008 y f18.012 a f18.017. El mismo banco confirmó que el lector
registró los siete cambios de modelo, filas y columnas ante el servicio
AT-SPI. Envió dos señales de cada tipo y llegaron ambas. La prueba unitaria
comprobó la prioridad baja y la conservación de cada repetición en la cola.
El protocolo de estas señales describe cambios de la tabla o del modelo.
La navegación por celdas y la actualización de una futura caché de tablas
quedan en sus puntos correspondientes.

## Cambio de página y foco legado por AT-SPI

- f18.056. El lector registró `document:page-changed` y el diagnóstico recibió
  las páginas 3 y 4 del mismo documento en ese orden. La prueba de cola confirmó
  que el último cambio sustituye al anterior del mismo documento y conserva los
  cambios de otro documento. La prioridad es normal.
- f18.057. El lector registró `focus:`. El proveedor emitió primero el foco
  legado sobre el panel C y después `object:state-changed:focused` sobre el panel
  A. El lector anunció el panel A. Con «Decir todo» leyó las dos frases previstas
  y el panel C se anunció al recibir su propio foco moderno, después del panel B. La cola conserva el foco
  legado con prioridad alta y conserva también el foco moderno.

Se usó el banco AT-SPI de Blindtext en Debian. `observaciones.txt` contiene
las señales y frases registradas.
