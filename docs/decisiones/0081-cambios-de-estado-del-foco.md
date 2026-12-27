# Cambios de estado del objeto enfocado

El lector dice los estados de un objeto al enfocarlo. Desde esta
decisión también dice los cambios de un estado del objeto que tiene
el foco, por ejemplo un espacio sobre una casilla: «marcada» y
después «no marcada».

El evento es `Object:StateChanged`, con el nombre del estado en el
detalle y 1 o 0 en el primer dato. Se atiende solo si es del mismo
bus y la misma ruta que el último foco. El anuncio sigue el mismo
camino que el de un foco: misma causa, mismo corte de lo anterior,
misma prioridad y las mismas marcas de latencia. No cuenta como un
foco para el límite de eventos.

La decisión es una función pura de `dominio`
(`decidir_cambio_estado`): recibe el rol, los estados con los que se
armó el último anuncio y los del espejo, y devuelve el dato a decir.
El lazo solo reúne los eventos de la tanda y habla. Los textos son
de `mensajes`. Sin reservas de memoria: los estados cambiados caben
en un arreglo fijo y la frase va al búfer fijo del lazo.

## Reglas

- Se dicen los estados que tienen texto, con la concordancia del
  rol. Al quitarse solo hay frase opuesta para marcado («no marcado»),
  seleccionado, presionado, y para el par expandido y contraído, uno
  por el otro. Los demás callan al quitarse.
- No se repite lo ya dicho: el lazo guarda los estados con los que
  armó el anuncio de foco y anuncia solo la diferencia. Los cambios
  que llegan en la misma tanda que el foco nuevo, o mientras el
  segundo tiempo del foco está en curso, ya están dichos. El par
  expandido y contraído da una sola frase aunque lleguen los dos
  eventos, en cualquier orden.
- Las reglas de qué estado se dice son las de enfocar: la ausencia de
  un estado se decide en un solo lugar (`se_dice_por_ausencia`) y
  sirve a los dos caminos.

## Estados que solo deciden

- Expandible: «contraído» se dice solo si el objeto es expandible, al
  enfocar y al cambiar.
- Seleccionable: «no seleccionado» se dice solo si es seleccionable.
- Verificable: un objeto verificable lleva marca aunque su rol no la
  prometa, así que se dice «no marcado» cuando falta.
- Obsoleto y desactualizado: un objeto en cualquiera de los dos no se
  anuncia al enfocarlo ni cuando cambia.
- Enfocado: un objeto que ya no tiene el foco no anuncia cambios.
- Sensible: ya decidía «no disponible» al enfocar; al cambiar no
  tiene frase propia.

El resto de los estados internos no tiene una decisión natural y
queda sin acreditar: no se inventaron reglas para cumplir la lista.
