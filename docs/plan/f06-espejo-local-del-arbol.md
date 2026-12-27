# f06: espejo local del árbol

objetivo: responder la mayoría de las preguntas sin salir del proceso, a la manera de newton.

crates: `infraestructura_atspi`.

depende de: f04, f05.

terminado cuando: en un cambio de foco común se hacen cero o un viaje por d-bus, medido, y una aplicación colgada no frena al lector.

cantidad de puntos: 37.

## puntos

- f06.001: diseñar la tabla por aplicación con identificadores compactos y sin punteros por objeto.
- f06.002: internar pares de bus y ruta en identificadores de 32 bits.
- f06.003: guardar por objeto: rol, estados, nombre, descripción, padre, cantidad de hijos, índice e interfaces.
- f06.004: guardar textos en una arena por aplicación.
- f06.005: escuchar `Cache.Ready` y llamar a `GetItems`.
- f06.006: llamar a `GetItems` al detectar una aplicación con caché lista.
- f06.007: procesar `AddAccessible` y `RemoveAccessible`.
- f06.008: aplicar `PropertyChange` al espejo sin consultar.
- f06.009: aplicar `StateChanged` al espejo sin consultar.
- f06.010: aplicar `ChildrenChanged` al espejo sin consultar.
- f06.011: marcar como desactualizado lo que el evento no trae.
- f06.012: marcar objetos destruidos con `defunct`.
- f06.013: medir cuánto cubre `GetItems` en cada toolkit y documentarlo.
- f06.014: comprobar qué pasa con `GetItems` en páginas enormes de chromium y firefox.
- f06.015: definir tope de memoria por aplicación y expulsión de lo menos usado.
- f06.016: detectar el soporte de conexión directa con `GetApplicationBusAddress`.
- f06.017: abrir conexión directa si la dirección difiere del bus.
- f06.018: cerrar la conexión directa cuando la aplicación se va.
- f06.019: medir viaje directo contra viaje por bus.
- f06.020: respetar `ATSPI_DISABLE_P2P` para comparar.
- f06.021: armar el lote de foco: rol, estados, atributos, relaciones, interfaces.
- f06.022: pedir el lote en una sola tanda sin esperar entre pedidos.
- f06.023: subir por los padres en lote hasta la ventana.
- f06.024: adelantar los hermanos del foco en listas y árboles.
- f06.025: precargar texto de la línea actual.
- f06.026: dar plazo a cada lote.
- f06.027: presentar lo que ya se tiene si vence el plazo, sin quedarse mudo.
- f06.028: anotar qué aplicaciones responden tarde.
- f06.029: evitar consultas a objetos en `ATSPI_STATE_MANAGES_DESCENDANTS` que puedan crear miles de hijos.
- f06.030: medir viajes por foco en gtk3, gtk4, qt, firefox, chromium y vscode.
- f06.031: comparar con la medición de orca en f01.
- f06.032: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f06.033: Presentar en dos tiempos: con lo que trae el evento y el espejo se arma y se manda a voz la primera parte (nombre y rol) sin esperar el lote; estado, posición y descripción se agregan cuando llegan, si el foco sigue vigente. El plazo del lote deja de estar en el camino del primer audio. Medir primer audio con espejo frío y caliente.
- f06.034: Reemplazar el plazo fijo de 250 milisegundos del lote por uno adaptado a cada aplicación: percentil 99 observado más un margen, con piso y techo.
- f06.035: Precalentar al activar una ventana: pedir en lote el foco actual y sus ancestros apenas llega `window:activate`, antes de la primera tecla.
- f06.036: Hacer que la precarga de hermanos (f06.024) sea de prioridad baja, acotada y cancelable por la siguiente tecla; medir cuántas precargas aciertan y cuántos viajes se gastan.
- f06.037: Medir la tasa de aciertos del espejo en uso real, por toolkit: focos resueltos con cero viajes sobre el total; mostrarla en `blindtext diagnostico latencia`.
