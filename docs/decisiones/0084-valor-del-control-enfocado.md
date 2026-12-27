# Cambios de valor del control enfocado

Una señal `Object.PropertyChange` con detalle `accessible-value`
activa una consulta individual `Properties.Get` de `Value.CurrentValue`.
La respuesta debe ser una variante con un doble finito. La consulta usa
el transporte cancelable de los lotes y se reserva una vez al arrancar.

La tanda reúne señales repetidas para el mismo objeto y propiedad. Si
llega otra tanda antes del anuncio, su consulta sustituye la anterior.
El resultado se usa si la referencia sigue apuntando al mismo objeto
vigente con foco. Al cambiar el foco o perder el bus se descartan
el pedido y el valor recordado.

El lector espera a que termine el anuncio de foco y dice el número
con coma decimal. Si el número coincide con el último que dijo para
ese foco, guarda silencio. Una barra de progreso sin foco queda fuera
de este recorrido.
