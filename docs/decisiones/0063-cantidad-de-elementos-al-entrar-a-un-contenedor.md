# 0063: el contenedor dice cuántos elementos tiene cuando se anuncia como ancestro nuevo

## contexto

Orca, al entrar a una lista, dice su tamaño («List with 3 items»). blindtext decía solo «lista.» y la
cantidad aparecía únicamente en «dónde estoy», dentro de la posición («uno de tres»). La diferencia
la sacó la comparación de paridad de f11.022 y el usuario la iba a notar al usar el lector en su PC.

El espejo ya guarda la cantidad de hijos del objeto y la corrigió la decisión 0061, así que el dato
está en el camino rápido, sin viajes al bus.

## decisión

- Cuando un contenedor se anuncia como **ancestro nuevo** en el primer tiempo de un foco, se dice su
  cantidad de hijos después del rol: «lista, 3 elementos.». El texto vive en `mensajes`
  (`escribir_cantidad_elementos`), con singular y plural propios («1 elemento», «3 elementos», «0
  elementos»); no se arma con formatos en el lazo.
- Qué roles la llevan lo decide `dominio::lleva_cantidad_de_hijos`, al lado de la regla de
  ancestros: listas, listas de pestañas, árboles, tablas, tablas en árbol, menús y menús
  emergentes. Son los contenedores por los que se camina adentro y donde el tamaño cambia cómo se
  navega.
- Quedan afuera la barra de menús —sus hijos son pocos, tienen nombre y se descubren moviéndose, y
  decir cuántos son en cada ventana agrega ruido— y las ventanas, diálogos y alertas, que no se
  recorren por hijos.
- Si la cantidad no está en el espejo, no se dice nada: no se inventa un número ni se pide al bus.
  El camino rápido del foco solo suma unas decenas de bytes en un búfer fijo que ya estaba
  reservado; `MAXIMO_BYTES_ANCESTRO` sube de 40 a 64 bytes de margen para que la cuenta entre en la
  reserva de la frase.
- «Dónde estoy» **no** repite la cantidad: ya dice la posición («uno de tres»), y sumarle «3
  elementos» al ancestro sería decir dos veces lo mismo. La prueba de punta a punta conserva esa
  línea sin cambios.

## consecuencias

- Al entrar a una lista por primera vez el lector dice, con la fila, «lista, 3 elementos. …»; al
  moverse entre filas no lo repite, porque el ancestro ya no es nuevo.
- La lista enfocada sin una fila enfocada sigue diciendo solo su rol. Queda como mejora futura
  decir la cantidad también ahí, cuando el foco cae en el contenedor y no en un hijo.
- Pruebas: `dominio`, qué roles la llevan y cuáles no; `mensajes`, singular, plural, cero y cantidad
  desconocida. La prueba de punta a punta estricta lo comprueba de punta a punta con la lista de
  tres filas del escenario de texto.
