# Los atajos del lector: decir todo, dónde estoy y salir (f11.015 a f11.018)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek`, GNOME Shell 48.7 headless, PipeWire 1.6.11 con sumidero nulo y la app GTK4 de prueba con el escenario `texto` (un `GtkTextView` largo, una entrada, una lista de tres filas y una casilla). Las teclas las manda el teclado virtual con `scripts/conducir-texto.py --modo atajos`. Datos en `2026-11-18-atajos-del-lector/`; el PCM del lector quedó en la VM.

## El esquema de atajos

La tecla del lector es Insert en escritorio y Bloq Mayús en portátil; el lector se queda con el perfil de escritorio por ahora (ver límites). Con la tecla del lector apretada:

- lector+flecha abajo: decir todo desde la posición.
- lector+Tab: dónde estoy.
- lector+Q: salir del lector.

El esquema vive en `dominio::ATAJOS_LECTOR`, con los nombres de las acciones (`ComandoLector`). La captura se pide con `SetKeyGrabs` al abrir el monitor —la aplicación no recibe las teclas capturadas— y la resolución del atajo la hace el lazo sobre cada tecla que el hilo de entrada le entrega, con el mismo seguimiento de Insert que usan las capturas.

## Lo dicho por paso

Corrida del diagnóstico (el mismo lazo del lector; `dicho` del interno):

- lector+flecha abajo: «linea uno», «linea tres», «linea de relleno uno», «linea de relleno dos», «linea de relleno tres»; la línea vacía se salta en silencio. Una flecha sola corta la lectura y su movimiento de cursor dice «en blanco».
- lector+Tab en el campo: «Texto de prueba, ventana. texto, editable, varias líneas».
- lector+Tab en la primera fila de la lista: «Texto de prueba, ventana. lista. primera, elemento de lista, seleccionado, uno de tres».
- lector+Tab en la casilla: «Texto de prueba, ventana. Recordar, casilla de verificación, no marcada».
- lector+Q: «Lector cerrado.» y el proceso sale con 0.

Comprobaciones del teclado:

- con lector+flecha abajo, la aplicación no movió su cursor: Insert+flecha abajo no llega a la aplicación (no hay ningún paso `cursor` entre el atajo y el corte).
- después de salir, una flecha sola volvió a mover el cursor de la aplicación 7 ms después de la tecla.
- con el lector muerto de SIGKILL, una flecha sola también llegó a la aplicación (`cursor 10` 6,9 ms después): el compositor suelta las capturas cuando muere el cliente.

## Latencias

- Dónde estoy, 30 repeticiones en el campo: de la tecla del tabulador al primer cuadro audible p50 12,78 ms, p95 21,52 ms, máximo 21,90 ms.
- Corte de decir todo, 77 cortes en 25 ciclos de arrancar y cortar, con las marcas internas del corte (`diagnostico latencia`): tecla a generación subida p50 0,27 ms; generación subida a primer cuadro tras el corte p50 12,42 ms y p95 21,04; tecla a primer cuadro tras el corte (`corte_total`) p50 12,42 ms, p95 21,04 ms. Queda en el orden del corte del hito (16,56 / 27,86 en `2026-11-18-hito1-externo.md`).
- La primera medición externa del corte de decir todo dio 165,67 ms y era un artefacto del método: con la flecha que corta, el anuncio del cursor («en blanco») arranca enseguida y sin un silencio de 1 ms en el medio, así que el tramo que empieza antes de la tecla sigue hasta la primera pausa interna de ese anuncio (~166 ms); el analizador atribuía esa subfrase a la voz vieja. La correlación lo confirma: la línea que sonaba («linea uno») correlaciona 0,644 en los 900 ms anteriores a la tecla y 0,100 en los 400 ms posteriores, o sea que la voz vieja se calla con el corte; y las frases que se oyen después son los anuncios del cursor, no líneas de decir todo encoladas. El salto de generación del motor descarta las órdenes encoladas con la época vieja (cada bloque se valida contra la época vigente al publicarse y al recibirse), y el lazo deja de pedir líneas con la primera tecla.
- El proceso dijo «Lector cerrado.» y salió con 0 en todas las corridas.

## Qué puntos quedan completos

- f11.015, decir todo básico: por líneas desde el cursor, encoladas de a una por delante de la que suena, corte por cualquier tecla, y el foco completo cuando no hay texto (dónde estoy).
- f11.016, dónde estoy básico: el foco completo desde el espejo, sin bus, con ancestros, estados presentes y ausentes, posición y descripción.
- f11.017, la tecla de salir: aviso hablado, capturas soltadas, ajustes y eventos restaurados por el camino normal de cierre, salida 0.
- f11.018, la cola con prioridades: la tabla `dominio::prioridad_de` y `SalidaVoz::anunciar`; la ventana sin foco y los avisos van con reemplazar. El motor ya tenía las cuatro prioridades con sus pruebas.

## Límites y lo que no se midió

- Solo se usa el perfil de escritorio (Insert). Bloq Mayús como tecla del lector queda pendiente: el lector lo captura como modificador, así que deja de funcionar el bloqueo de mayúsculas, y por eso no puede ser el perfil por omisión; tiene que ser una elección explícita del usuario (un perfil de portátil en la configuración) y el esquema además exige el estado xkb en cero, con lo que con Bloq Mayús encendido el atajo no resolvería hasta ajustar esa máscara.
- La tabla exige el estado xkb exacto en cero: con Bloq Mayús encendido, el estado lleva el bit de bloqueo y el atajo no resolvería. No se probó ese caso.
- Decir todo solo se probó en un `GtkTextView`; las líneas vacías se saltan en silencio (no dicen «en blanco», a diferencia del anuncio de línea del cursor).
- Las notificaciones con prioridad baja están en la tabla pero todavía no hay quien las diga.
- El corte de decir todo se midió una sola vez; la cifra incluye los búferes del grafo, no solo el corte.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM `cargo build --release -p arranque --bin blindtext`.
2. `flock ~/verificar.cerrojo scripts/medir-texto.sh --salida PREFIJO --comando hablar-foco --modo atajos --intervalo-ms 3500` (o `--comando lector`).
3. Latencias: `--modo donde-estoy --repeticiones 30 --intervalo-ms 1500` y `python3 scripts/analizar-atajos.py PREFIJO.pasos PREFIJO.teclas --tramos PREFIJO.tramos --modo donde-estoy`; el corte, con `--pcm PREFIJO.pcm --modo corte`.
4. Teclado tras un cierre violento: `--senal KILL` mata el lector antes del guion y la flecha del guion tiene que llegar a la aplicación.
