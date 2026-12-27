# Presupuestos de los manejadores AT-SPI

El diagnóstico `arbol --vivo` informa un registro `tiempo_manejador`
para cada recorrido del servicio. Incluye el presupuesto, el número
de señales atendidas, los excesos y el máximo en nanosegundos.
El presupuesto declarado es de 200 µs, tomado de E1. Cada observación
abarca el despacho de la señal y la aplicación al espejo. Los
contadores se reservan al crear el servicio.

## Impacto sobre el foco

El banco sintético de Debian pasó la compuerta de latencia antes y
después de agregar la instrumentación. Son p95 y p99, en µs.

- Evento recibido a filtrado, E1. 124 y 175 antes, 121 y 171 después.
- Filtrado a decisión. 52 y 58 antes, 48 y 98 después.
- Decisión a foco resuelto con espejo caliente, E3. 22 y 33 antes,
  19 y 36 después.

Hubo 1991 pruebas de comportamiento aprobadas y ocho compuertas en
verde. El tope de 200 µs se prueba en el límite y con un exceso de
un nanosegundo.
Evidencia Linux.

## Reinscripción de eventos

El proveedor del banco demoró 800 ms el primer RegisterEvent que siguió
a Socket.Available. El lector consultó GetState a 729 ms del cambio de
foco antes del arreglo y a 1,0 ms después. El nuevo lector envió el
pedido mientras el registro todavía retenía su respuesta. Ambas
corridas registraron 32 suscripciones, pidieron la lista de aplicaciones
y dijeron ambos focos.
Traza de las dos corridas.

La corrección conserva un solo pedido de reinscripción en vuelo y
agrupa los avisos repetidos. Debian aprobó ocho compuertas y 1992 pruebas.
Evidencia Linux.

## Lista de aplicaciones

El proveedor retuvo 800 ms el primer GetChildren tras las 32
suscripciones del registro. El lector consultó GetState a 0,69 ms de
la señal de foco, recibió la lista más tarde y dijo ambos focos una
vez. Una prueba del estado interno verifica que una baja invalida
la lista pendiente y que el servicio limita el reintento a una vez.
Traza en Debian.

## Recarga de caché

El proveedor emitió Cache.Ready y demoró la respuesta de GetItems
800 ms. El lector consultó GetState 725 ms después de la señal de
foco, cuando la respuesta de GetItems ya había llegado.
Traza con espera.

El candidato en Debian consultó el foco a 1,10 ms de la señal
mientras aún esperaba `GetItems`. Con `ToolkitName` demorado
en el alta de otra aplicación, el primer `GetState` llegó a
724,43 ms con la espera y a 0,63 ms con el alta diferida.
La reinscripción y la lista de aplicaciones dieron 1,03 ms y
0,95 ms en el mismo candidato. Cada corrida dijo los dos focos
una vez. Debian aprobó ocho compuertas y 1996 pruebas.
Altas y caché.
Evidencia Linux.
