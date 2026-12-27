# 0061: la cantidad de hijos del espejo no se infla con altas repetidas

## contexto

el «dónde estoy» de la primera fila de una lista de tres decía «uno de cuatro». la frase sale del
tamaño del grupo, que el lazo toma de la cantidad de hijos que el espejo guarda del padre
(`objeto_del_espejo`); el índice en el padre viene del caché y era correcto.

evidencia (2026-11-20, vm, instrumentación temporal del espejo y de los eventos, escenario `texto`
de la prueba de punta a punta):

- el caché de GTK4 trae la lista con tres hijos y las tres filas ya materializadas.
- después, GTK4 manda `object:children-changed:add` para esas mismas tres filas, con su índice
  (`dato1` 0, 1 y 2) y la referencia de la fila en el valor.
- el espejo aplicaba el alta y sumaba uno a la cantidad de hijos del padre aunque el hijo ya
  estuviera en el espejo y ya fuera hijo de ese padre: tres, después cuatro.
- entre un alta y la siguiente, una señal `AddAccessible` del caché volvía a fijar la cantidad en
  tres, y el alta siguiente la dejaba en cuatro otra vez. por eso el defecto se veía a veces: el
  «dónde estoy» leía la cantidad justo después de un alta.

## decisión

- un `children-changed:add` suma uno a la cantidad de hijos del padre solo si el hijo no estaba ya
  contado: si el espejo no lo conoce, o lo conoce con otro padre.
- un `children-changed:remove` resta uno solo si el hijo estaba contado: si el espejo lo conoce y su
  padre es ese objeto. quitar un hijo que el espejo nunca tuvo no cambia el total.
- el resto del manejo no cambia: el padre queda con los hijos obsoletos, el índice del hijo se
  actualiza en el alta y el hijo conocido se quita del espejo en la baja.
- no se consulta al bus para arreglar la posición: GTK4 sí manda los eventos y el error estaba en
  cómo se aplicaban.

## consecuencias

- la posición de una fila usa la cantidad real de filas de la lista, sin depender de que el caché
  y las altas coincidan en el momento de la lectura.
- la prueba de punta a punta pasa con «uno de tres» de forma estable: cinco corridas seguidas en la
  vm, todas verdes, sin normalizar la salida.
- qué se pierde: un toolkit que avise el alta de un hijo que ya estaba, pero con un índice distinto
  porque lo movió, no cambia el total (es correcto) aunque el padre queda marcado con los hijos
  obsoletos y el próximo lote lo vuelve a pedir.
