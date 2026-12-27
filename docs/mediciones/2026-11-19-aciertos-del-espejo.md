# Tasa de aciertos del espejo por toolkit (f06.037)

Fecha: 2026-11-19. Punto f06.037 de `docs/plan/f06-espejo-local-del-arbol.md`: focos resueltos con cero viajes al bus sobre el total, por toolkit, en uso real, y mostrada en `blindtext diagnostico latencia`. Datos crudos (las líneas `aciertos_espejo` y la línea de cierre de cada corrida) en `docs/mediciones/2026-11-19-aciertos-del-espejo/`.

## Qué se cuenta

- Un foco es un acierto si su lote de foco (`ResultadoLote`, de `infraestructura_atspi`) terminó completo con `viajes == 0` y sin vencer el plazo: el espejo ya tenía todo lo que el primer y el segundo tiempo necesitan y no hubo ningún viaje de ida y vuelta al bus. Es la misma cuenta que dice «un lote de foco cuesta 1 viaje la primera vez y 0 la segunda» en `2026-11-02-f06-espejo.md`, ahora por foco y en uso real.
- Se cuenta cuando el lote termina (`avanzar_lote` del lazo del lector). Un lote cancelado porque llegó otro foco antes de terminar no se cuenta ni como acierto ni como fallo: el último foco gana y ese foco ya no existe. Un lote que falla (`lotes_fallidos`) tampoco se cuenta.
- El toolkit sale de la propiedad `ToolkitName` de la aplicación, que el servicio lee una sola vez al incorporarla (`ServicioEspejo::etiqueta_de`). Si la aplicación no la contesta, se usa el nombre de su objeto raíz y la línea lo dice con `origen=aplicacion`. Si no hay ni uno ni otro, el grupo se llama `desconocido` con `origen=ninguno`. El nombre se limpia de espacios y comillas (se cambian por `_`) para que la línea se lea de vuelta campo por campo. Hay ocho grupos por corrida; los siguientes se suman en `otros`.
- Camino rápido: la tabla es un arreglo fijo (`lector/lazo/aciertos.rs`), la búsqueda es lineal sobre ocho entradas y el nombre vive en un `TextoFijo`. No reserva memoria, no bloquea ni escribe registros.
- Salida: `diagnostico hablar-foco` imprime al cerrar una línea por toolkit, `aciertos_espejo: toolkit=GTK origen=toolkit focos=N cero_viajes=M`. `blindtext diagnostico latencia ARCHIVO` las lee (texto o json), suma los grupos repetidos y escribe por toolkit `focos`, `cero_viajes` y `tasa_por_mil` (entero: 966 es 96,6 %) y una línea `aciertos_espejo_total`. Los textos están en el crate `mensajes`. Pruebas: `lazo/aciertos.rs`, `latencia/aciertos.rs`, `latencia/lectura.rs`, `latencia/mod.rs` y `servicio/etiquetas.rs`.

## Cómo se midió

- VM de pruebas (Debian 13, 4 vCPU compartidas con otros dos trabajos), GNOME Shell 48.7 headless en Wayland, at-spi 2.62 del prefijo `~/.local/opt/blindtext`, PipeWire 1.6.11 privado con sumidero nulo, binario `release` de esta rama.
- Receta de `scripts/pruebas-hablar-foco.sh`: la aplicación mueve el foco cada medio segundo entre una entrada y dos botones y el teclado virtual de mutter activa la ventana. Para otros toolkits se agregó la opción `--aplicacion "COMANDO"`, que lanza ese comando en lugar de la aplicación GTK4 (por ejemplo `scripts/prueba-aplicacion-gtk.py 3 40` para GTK3).
- Cada corrida es de unos 40 segundos con `--eventos 60`.

## Tasa por toolkit

Cinco corridas con la aplicación GTK de prueba (tres de GTK4 y dos de GTK3), sumadas. Cada línea es un toolkit, con focos totales, focos con cero viajes y la tasa:

- GTK4 (`toolkit=GTK`, `origen=toolkit`): 169 focos, 159 con cero viajes, 94,1 %. Por corrida: 72 y 69, 73 y 69, 24 y 21.
- GTK3 (`toolkit=gtk`, `origen=toolkit`): 303 focos, 297 con cero viajes, 98,0 %. Por corrida: 153 y 150, 150 y 147.
- gnome-shell (`toolkit=clutter`): 4 focos, 0 con cero viajes, 0 %. Un foco por corrida, la ventana «Main stage» del arranque.
- Total de las cinco corridas: 476 focos, 456 con cero viajes, 95,8 %.
- Qt (designer6, qdbusviewer6, linguist6 y assistant6, 7 corridas): 7 focos, 0 con cero viajes, todos bajo `toolkit=desconocido`. Es un dato sin valor estadístico: ver la sección de Qt.

Lo que `blindtext diagnostico latencia` escribe con esas líneas (ejemplo con las dos primeras corridas de GTK4, juntas):

- `aciertos_espejo: toolkit=GTK origen=toolkit focos=145 cero_viajes=138 tasa_por_mil=951`
- `aciertos_espejo: toolkit=clutter origen=toolkit focos=2 cero_viajes=0 tasa_por_mil=0`
- `aciertos_espejo_total: focos=147 cero_viajes=138 tasa_por_mil=938`

## Qt

- Qt no tiene tasa medible hoy. Su espejo está vacío (`diagnostico arbol`: `objetos=0`, `GetItems` de 104 bytes en formato viejo, sin conexión directa, `directa=sin_respuesta`), así que todo foco de Qt necesita el lote y la tasa esperada es cero. Es la misma conclusión de `2026-11-05-f06-toolkits.md` (Qt: el caché no trae el árbol).
- Con `hablar-foco` cada corrida de Qt dio un solo foco de la aplicación y quedó en `toolkit=desconocido`: el lector no tenía el toolkit de esa aplicación al contar. Corrida con el lector que la descubre ya abierta (`diagnostico arbol`, datos en `arbol-qt-descubrimiento.txt`): la misma aplicación informa `toolkit=Qt`. Con `hablar-foco` la aplicación se lanza después del lector, así que entra por alta tardía; no se investigó por qué ahí `ToolkitName` no llegó.
- Las aplicaciones Qt no mueven el foco por sí solas como la de prueba GTK, y el teclado virtual del guion solo manda Alt+Tab y letras: no hay forma, con lo que existe, de pasarles un foco tras otro. No se escribió una aplicación Qt de prueba (no hay PyQt ni PySide en la VM y no se instaló nada).
- Varias corridas de designer6, qdbusviewer6, linguist6 y assistant6 terminaron en `Segmentation fault` de la aplicación Qt dentro de esta sesión GNOME headless; con una configuración de usuario descartable (`XDG_CONFIG_HOME`) no se repitió. No se atribuyó la causa.

## Lo que muestran los datos

- Los fallos de GTK son los primeros focos de cada objeto. En cada corrida `viajes` (los viajes totales del lector) coincide con los focos que no fueron aciertos: cada fallo costó exactamente un viaje. La aplicación de prueba tiene tres objetos enfocables (la entrada y dos botones): el primer foco a cada uno se resuelve con un viaje y los siguientes con cero. La tasa de una corrida corta sube con la duración: a más focos sobre los mismos objetos, más cerca del cien por ciento.
- GTK3 y GTK4 se agrupan por separado porque informan nombres distintos: `gtk` en minúsculas para GTK3 y `GTK` para GTK4. Con la aplicación de prueba no se puede decir cuál de los dos es mejor: tiene los mismos tres objetos y la cuenta depende de cuántos focos se hagan.
- `clutter` es el propio gnome-shell: un foco a la ventana «Main stage» al empezar que costó un viaje. Aparece una vez por corrida y es el único foco de ese toolkit.
- La tasa no mide si la frase se dijo bien ni cuánto tardó: solo si hubo viaje. Un acierto es el camino de decenas de microsegundos de `2026-11-16-esqueleto-andante.md`; un fallo es de unos 5 ms (4,98 y 5,14 ms en esa medición).

## Límites

- Aplicación de juguete: tres objetos enfocables, siempre los mismos. La tasa real de un usuario depende de cuántos objetos distintos recorre; en uso real habría más fallos de primer foco. No es una medición de aplicaciones reales (navegadores, editores, terminales).
- Qt: no hay tasa (ver la sección de Qt).
- No se probó Firefox ni Chromium. Chromium no respondió en la VM en `2026-11-05-f06-toolkits.md`.
- Los lotes cancelados y los fallidos no entran en la tasa. En las corridas fueron pocos (un lote cancelado en una corrida GTK4 y dos en una GTK3), pero cuando el usuario cambia de foco más rápido que lo que tarda un viaje la tasa no los ve.
- Una VM de cuatro CPU compartidas: no cambia la cuenta de viajes, pero sí lo que tarda cada uno.
