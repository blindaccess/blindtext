# Viajes por foco, aciertos y latencia por toolkit, con Orca al lado (f06.030 y f06.031)

Fecha: 2026-11-20. Mide, con el lector real y con Orca, un recorrido de foco comparable en GTK3, GTK4, Qt, Firefox y Chromium: Tab entre 12 botones y flecha abajo en una lista de 40 filas. Datos crudos, uno por corrida, en `docs/mediciones/2026-11-20-viajes-por-toolkit/`; el resumen que sale de ellos es `resumen.txt` de ese directorio.

## Cómo se midió

- VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU compartidas con otros trabajos), GNOME Shell 48.7 headless, at-spi 2.62 del prefijo, PipeWire 1.6.11 privado con sumidero nulo, Orca 51.1 con speech-dispatcher privado y espeak-ng, blindtext release 1.02.25 (la rama sin cambios de código). Qt 6.8.2 con PyQt6 6.9 (se instaló `python3-pyqt6` con apt), Firefox ESR 153.7.0, Chromium 156.0.8078.79.
- Una corrida por toolkit, recorrido y lector, de 12 teclas cada una, con 6 s entre teclas (lo dicho de un control termina antes de la tecla siguiente). Guion: `scripts/medir-viajes-toolkit.sh`, que llama a `scripts/medir-externo-foco.sh` con `--aplicacion` y los escenarios nuevos `tab` y `flecha`; las aplicaciones son `scripts/aplicacion-toolkit.py` (GTK3, GTK4, Qt) y la página de `scripts/pagina-toolkit.py` (Firefox y Chromium en modo kiosco, uno a la vez). Resumen: `scripts/resumir-viajes-toolkit.py`.
- De tecla a primer sonido, medido desde afuera y con la misma herramienta para los dos lectores: la hora de la tecla del teclado virtual de Mutter y el primer tramo con señal del monitor del sumidero nulo (`scripts/analizar-medicion-externa.py --escenario tab|flecha`, sin calibración, cifras crudas).
- De evento recibido a primer cuadro audible, viajes y aciertos: solo blindtext, de las marcas internas del lector (`blindtext diagnostico latencia` y la línea `hablar_foco_fin`).
- Viajes por foco es `viajes` sobre `focos` del cierre de la corrida. Los focos incluyen los del arranque (ventana y gnome-shell), así que son unos 3 más que las teclas. Los aciertos son los focos del toolkit resueltos con cero viajes, de la línea `aciertos_espejo` (f06.037).
- Con 12 muestras por corrida, p95 y p99 son el máximo: se anotan, pero no son estadística.

## Resultados por toolkit

Cifras en milisegundos. Externo es de tecla a primer sonido (p50 / p95); interno, de evento recibido a primer cuadro audible (p50 / p95).

- GTK3, Tab: blindtext externo 11,04 / 22,68, interno 9,02 / 20,35; viajes 13 en 15 focos (0,87 por foco); aciertos 1 de 14. Orca externo 39,04 / 49,71.
- GTK3, flecha en lista: blindtext externo 15,70 / 30,32, interno 12,83 / 21,47; viajes 13 en 16 focos (0,81); aciertos 1 de 14. Orca externo 34,77 / 46,30.
- GTK4, Tab: blindtext externo 10,95 / 19,28, interno 10,14 / 17,75; viajes 13 en 15 focos (0,87); aciertos 1 de 13. Orca externo 40,29 / 51,93.
- GTK4, flecha en lista: blindtext externo 15,42 / 22,72, interno 14,49 / 21,44; viajes 14 en 15 focos (0,93); aciertos 0 de 13. Orca externo 39,41 / 49,31.
- Firefox (Gecko), Tab: blindtext externo 12,68 / 6018 (ver más abajo), interno 9,59 / 21,29; viajes 6 en 16 focos (0,38); aciertos 11 de 13. Orca externo 23,62 / 37,43.
- Firefox, flecha en una lista `select`: blindtext externo 18,11 / 6034, interno 10,49 / 64,11; viajes 18 en 15 focos (1,20); aciertos 0 de 13. Orca externo 51,85 / 6040.
- Chromium, Tab: blindtext externo 10,04 / 134,71, interno 7,31 / 22,09; viajes 15 en 16 focos (0,94); aciertos 1 de 14. Orca externo 40,70 / 72,41.
- Chromium, flecha en una lista `select`: blindtext externo 16,88 / 22,80, interno 16,20 / 20,04; viajes 16 en 13 focos (1,23); aciertos 0 de 13. Orca externo 38,98 / 47,05.
- Qt: sin cifras de latencia ni de viajes para blindtext, porque blindtext hace caer la aplicación (primer defecto, más abajo). Orca sí la recorre completa: Tab externo 41,32 / 52,44 y flecha 40,39 / 53,87, con 12 de 12 teclas dichas y la aplicación viva hasta el plazo.

## Contra Orca (f06.031)

- En los cinco toolkits donde los dos lectores hablan, blindtext arranca la voz de 10 a 18 ms después de la tecla en p50, y Orca de 35 a 52 ms. La excepción de Orca es Firefox con Tab (23,6 ms), donde la diferencia es la menor: 11 ms contra 12,7.
- La ventaja de blindtext en p50 es de 2 a 4 veces en los casos limpios: GTK3 Tab 11,0 contra 39,0; GTK4 Tab 10,9 contra 40,3; Chromium flecha 16,9 contra 39,0. Es consistente con `2026-11-20-hito1-1.02.23.md` (flecha en lista GTK4: 20,35 contra 38,50).
- Viajes al bus de Orca no se midieron: Orca no cuenta los suyos y no se contó en el cable. Queda pendiente con una captura del bus de accesibilidad (se hizo para Qt, ver abajo, con `dbus-monitor` sobre la dirección que da `org.a11y.Bus`).

## Qué dicen los números

- En un recorrido de objetos nuevos el espejo no acierta: cada foco de GTK3, GTK4 y Chromium cuesta casi exactamente un viaje (0,8 a 0,9 por foco en los 12 controles distintos, 1 o más en las listas), y los aciertos son 0 o 1 de 13. La tasa de 94,1 % de GTK4 y 98,0 % de GTK3 de f06.037 era de una aplicación de tres objetos que se repetían; con 12 botones distintos y 12 Tab no hay una segunda visita. En uso real la tasa depende de cuántas veces se vuelve a los mismos controles.
- Firefox es la excepción con Tab: 11 de 13 focos con cero viajes. El caché de Gecko trae el árbol de la ventana entera con atributos y relaciones; los botones ya estaban. En la lista `select` no: las opciones no están en el espejo y cada flecha cuesta 1 o más viajes (18 viajes en 15 focos).
- El viaje no está en lo que se oye: la primera parte sale del espejo antes del lote. De evento a primer cuadro audible el p50 interno es de 7 a 16 ms en todos los toolkits, con o sin viaje, igual que en `2026-11-20-adelantos-f06.md`. Esta medición lo confirma con Firefox y Chromium, que son los toolkits donde el viaje es más lento.
- Esta cifra no sale de una aplicación real con mucho contenido: son páginas de 12 botones o 40 opciones. Con una página enorme la ruta de los viajes puede ser otra (`2026-11-05-f06-toolkits.md`).

## Defectos y observaciones

1. **Defecto: blindtext hace caer las aplicaciones Qt.** En seis corridas de blindtext con Qt (PyQt6, Qt 6.8.2) la aplicación terminó con `Segmentation fault` (código 139) unos segundos después de recibir el foco, con 2 o 3 Tab o flechas ya mandadas de 12. Se conservan tres: `qt-tab-blindtext.app` y `qt-flecha-blindtext.app` (con el código de salida) y la corrida de captura del bus en `qt-depuracion/`. Orca, en las mismas condiciones, no la tumba: `qt-tab-orca.app` y `qt-flecha-orca.app` terminan por el plazo (código 124) y Orca dice 12 de 12 controles. En una primera corrida de captura sin teclado virtual, es decir, sin activar la ventana, la aplicación tampoco cayó (código 124); esa salida se sobrescribió y no se conserva.
   - Evidencia en `qt-depuracion/qtdep-monitor-hacia-qt.txt`: la activación de la ventana (`Window:Activate`, `Focus`) llega y blindtext responde con una ráfaga de 14 llamadas en unos 150 microsegundos (`GetAll` de propiedades, `GetIndexInParent`, `GetRole`, `GetState`, `GetInterfaces`, `GetAttributes` y `GetRelationSet` sobre los dos objetos `.../2147483648` y `.../2147483649`); 4 ms después el bus informa `NameLost` del nombre de la aplicación. En una de las corridas Qt registra justo antes del fallo `AtSpiAdaptor::accessibleInterface does not implement "GetAll"` (`qt-tab-blindtext.app`); con Orca, que pide `GetLocale` objeto por objeto, el mismo mensaje sale con `GetLocale` y la aplicación sigue.
   - Qué no se sabe: cuál de las llamadas lo causa. Un sondeo con las mismas llamadas desde un script (`qt-depuracion/sondeo-llamadas-1.txt`) tumbó la aplicación en 2 de 5 casos, sin patrón por llamada, así que parece un fallo de Qt con la concurrencia de pedidos o con `GetAll` sobre objetos sin esa interfaz.
   - Propuesta: (a) sacar un volcado (`coredumpctl` o `gdb` sobre la aplicación) para ver dónde cae Qt; (b) mientras tanto, mandar a una aplicación Qt un pedido a la vez, sin `GetAll`, y sin `GetRelationSet`; el lote ya distingue toolkits por `ToolkitName`; (c) una prueba de regresión con la aplicación `scripts/aplicacion-toolkit.py qt controles`, que cae en cada corrida con el lector actual. No se arregló: toca el lote de foco y el espejo, no es un cambio trivial.
2. **Qt sin espejo y sin toolkit.** El caché de Qt sigue vacío (`GetItems` de 104 bytes en formato viejo, `objetos=0`, ver `2026-11-05-f06-toolkits.md`) y los focos de Qt se cuentan bajo `toolkit=desconocido` salvo uno de una corrida (`toolkit=Qt`). Por eso no hay tasa de aciertos de Qt: antes de que la aplicación caiga solo dice «Main stage, ventana».
3. **Observación: primera tecla sin voz en Firefox.** Los p95 de Firefox (6018, 6034 y 6040 ms) son una tecla sin sonido: el primer tramo con señal es el de la tecla siguiente, 6 s después. Pasa con los dos lectores y las dos pruebas, así que es de la página recién abierta en modo kiosco (el primer Tab o flecha cae antes de que la página tenga el foco), no del lector. Sin esa tecla el p95 de Firefox sería del orden de los demás; no se repitió la serie para confirmarlo.
4. **Observación: dos puntas sin atribuir.** Chromium con Tab: blindtext p95 134,71 ms y Orca 72,41 contra p50 de 10 y 41 ms: una tecla de 12 en cada uno. Firefox con flecha, interno 64,11 ms de p95, una tecla de 12. Con una corrida de 12 teclas no se puede decir si es el navegador, la VM compartida o el lector.
5. **Observación: lista de Firefox y Chromium.** En el `select` las opciones no entran al caché y no hay aciertos; en Chromium el espejo tampoco los tiene. Es la misma conclusión de f06.024: el viaje queda fuera del primer anuncio.
6. **Infraestructura:** el teclado virtual de Mutter no abrió en tres intentos seguidos en dos corridas de Orca con Qt (la primera vez); `scripts/medir-viajes-toolkit.sh` repite hasta tres veces. Ya estaba descrito en `2026-11-20-hito1-1.02.23.md`.

## Toolkits que quedaron afuera

- VS Code: no se midió. No está en los repositorios de Debian 13; hace falta el paquete de Microsoft (unos 100 MB) y la VM tiene 3 GiB con otros trabajos a la vez. Su motor es el mismo Chromium que sí se midió (Electron expone el árbol por el mismo camino), pero no hay medición propia: queda pendiente, con una aplicación real, y no se debe asumir que da lo mismo.
- Qt: se pudo levantar y Orca lo recorrió, pero blindtext lo tumba (defecto 1), así que no hay viajes ni latencia de blindtext sobre Qt.
- Chromium respondió esta vez (en `2026-11-05-f06-toolkits.md` no respondía): con `--force-renderer-accessibility --ozone-platform=wayland --kiosk --disable-gpu` apareció en el bus de accesibilidad y blindtext lo habló.

## Límites

- Una corrida por celda, 12 teclas, una VM de CPU compartidas: sirve para comparar y ordenar (riesgo r08), no para fijar cifras. Las cifras externas incluyen la vía de observación (un ciclo de audio del monitor del sumidero) en los dos lectores; no se restó calibración.
- Aplicaciones de juguete de 12 botones o 40 filas. No se probó una página grande ni una lista virtualizada.
- Tab recorre 12 controles distintos: es el peor caso para el espejo (nunca hay segunda visita). No se midió un recorrido que vuelva a los mismos controles; la tasa de f06.037 es el otro extremo.
- No se midió Orca en viajes, y el método de Orca es el de tramos del hito 1 (silencio previo a la voz nueva), con 6 s entre teclas.
- Tres de las seis caídas de Qt con blindtext y la corrida sin teclado virtual se sobrescribieron al repetir con el mismo prefijo; se conservan las dos de la matriz final, la de captura del bus y los sondeos. `sondeo-llamadas-2-sin-llamadas.txt` es el control: cuatro corridas con la ventana activada y sin más llamadas que el sondeo del objeto, la aplicación quedó viva en las cuatro.

## Reproducción

1. `scripts/vm.sh sincronizar` y compilar en la VM `cargo build --release -p arranque --bin blindtext` dentro de `flock -o ~/verificar.cerrojo nice -n 19`.
2. `scripts/medir-viajes-toolkit.sh DIRECTORIO --toolkits "gtk3 gtk4 qt firefox chromium"` (cada corrida toma el cerrojo de la VM por su cuenta; tarda 2 a 4 minutos por celda).
3. `scripts/resumir-viajes-toolkit.py DIRECTORIO --blindtext target/release/blindtext`.
