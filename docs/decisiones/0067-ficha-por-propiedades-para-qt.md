# 0067: a Qt, y a las aplicaciones sin toolkit, la ficha se les pide propiedad por propiedad

## contexto

El lote de foco pedía la ficha de cada objeto con `Properties.GetAll` de `Accessible` (nombre,
descripción, padre y cantidad de hijos en un pedido). Qt 6.8.2, el de Debian 13, atiende at-spi en
`AtSpiAdaptor::handleMessage` y arma el nombre de la propiedad con `message.arguments().at(1)`; en
`GetAll` hay un solo argumento, así que lee fuera de la lista y la aplicación cae con `SIGSEGV`. El
diagnóstico y la pila están en `docs/mediciones/2026-11-20-qt-cae.md`. Orca no manda `GetAll` a las
aplicaciones: pide cada propiedad con `Properties.Get`.

## decisión

- `ModoFicha` en `infraestructura_atspi::lote`: `GetAll`, un solo pedido, para GTK, Gecko y
  Chromium; `PorPropiedades`, cuatro `Properties.Get` (`Name`, `Description`, `Parent`,
  `ChildCount`) en la misma ronda y en paralelo, para Qt y para las aplicaciones cuyo toolkit no se
  conoce.
- La regla es `ModoFicha::de_toolkit`: mira la etiqueta que respondió `ToolkitName` al incorporar la
  aplicación. Un nombre que empieza con `Qt` (sin distinguir mayúsculas) va por propiedades; sin
  etiqueta de toolkit también. El resto sigue con un pedido.
- La respuesta de cada `Properties.Get` escribe un dato de la ficha (`EditorObjeto::nombre`,
  `descripcion`, `padre`, `hijos`), que son las cuatro partes de la ficha vieja; `ficha` sigue
  existiendo para `GetAll` y las llama.
- `CONSULTAS_DEL_PLAN` pasa de 7 a 10.
- El recorrido vivo del diagnóstico (`diagnostico arbol --vivo`) usa la misma regla: la consulta de
  la ficha de cada nodo sale de `ModoFicha::de_toolkit` con el toolkit de la aplicación que se
  recorre, y el modo decide cuántos pedidos lleva el lote del nodo (uno de `GetAll`, o cuatro de
  `Properties.Get`).

## consecuencias

- La aplicación Qt de prueba sobrevive 12 de 12 teclas en tres corridas; antes caía a las 2 o 3.
- GTK no cambia de camino: sigue con un solo `GetAll` por objeto.
- La aplicación Qt ahora también se oye: en las corridas finales blindtext dijo los doce botones
  («Botón 1, botón» y siguientes) y la aplicación quedó viva hasta el plazo. Antes del arreglo no
  decía nada: los cuatro escritores de la ficha, al separarse, olvidaban limpiar la marca de
  «nombre obsoleto» cuando el texto entraba, y el objeto quedaba como marcador.
- `diagnostico arbol --vivo` ya no manda `GetAll` a Qt. Para no pasar los topes, la lectura de un
  nodo se mudó a `infraestructura_atspi::recorrido_vivo::nodo`, y la elección del modo queda en una
  función pura con su prueba (`consultas_del_nodo`), que no necesita bus.

## la prueba contra la aplicación Qt

`scripts/aplicacion-toolkit.py qt controles` en una sesión aislada con gnome-shell headless, y
después `blindtext diagnostico arbol --vivo` sobre esa aplicación:

- con el arreglo, cinco corridas: el diagnóstico termina bien y la aplicación sigue viva en las
  cinco; en cuatro de ellas el recorrido trajo el árbol completo (unos 330 renglones);
- con la regla vieja forzada a propósito (`ModoFicha::GetAll` siempre), dos corridas: las dos
  recorrieron el árbol y **la aplicación cayó** (`SIGSEGV` de Qt 6.8 al recibir `GetAll`).
