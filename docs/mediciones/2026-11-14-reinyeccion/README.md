# Latencia de dos recorridos de entrada propios

Fecha: 2026-11-14 Córdoba. VM201 Debian, kernel 6.12.116+deb13-amd64, compilación release anterior al incremento a 1.01.80. Binario `latencia_reinyeccion`, SHA256 `8bc914b6c63bce0c92e30f1333654cbe081e43f7ab9f936242ab9930ce1d25b3`.

Se comparan lectura directa y reinyección, en el mismo hilo, exclusivamente entre tres dispositivos uinput creados por la sonda. Todos se identifican por sysname exacto y se capturan antes de emitir. No se utiliza teclado físico, sesión gráfica ni aplicación como destino. La política del reinyector deja pasar todos los códigos de este ensayo.

El inicio se toma antes de encolar EV_KEY y SYN_REPORT en la fuente; el fin, después de leer ambos eventos completos del observador. Se incluyen envío de la fuente, lectura de destino, turnos del motor y planificación dentro del intervalo. El reinyector se avanza hasta SinDatos, con presupuesto y plazo acotados. Las comprobaciones de cola vacía y correspondencia del informe rodean la medición y cualquier error invalida el proceso entero. No se interpreta el timeval de input_event: todos los offsets pertenecen a una base Instant por proceso.

Dos procesos independientes. Cada uno ejecuta veinte pares de calentamiento y quinientos pares medidos. Un par contiene press/release y ambas rutas: 2080 filas por proceso, 1000 mediciones por ruta. Códigos alternados 30, 48 y 42; se invierte el orden directo/reinyectado en pares consecutivos. No hay repetición automática ni filtros de comandos en este ensayo.

Resultados finales en ns, conservando cada CSV y el resumen independiente:

- Proceso 1: mediana directa 975; reinyectada 2216. P95 directa 1505; reinyectada 2773. Diferencia entre muestras homólogas vecinas: mediana 1244, P95 1832, media 1240,368.
- Proceso 2: mediana directa 977; reinyectada 2198. P95 directa 1499; reinyectada 2743. Diferencia: mediana 1255, P95 1808, media 1171,296.
- Se conservan diferencias negativas y valores extremos. Muestras vecinas no son el mismo evento físico; el orden alternado no prueba causalidad de cada diferencia. Los datos incluyen calentamiento, que se excluye únicamente del resumen estadístico.

Esto describe el costo software de este montaje, sin transporte IPC ni hilos distintos. No mide latencia física, demora del compositor o de una aplicación, ni ofrece un plazo bajo otra carga. El respaldo productivo aún requiere traspaso coherente del estado de teclas físicas y autorización del helper.

Control de instrumentación: cero reservas Rust en cada recorrido exitoso y control positivo con reserva deliberada. No se atribuye esa garantía a C o al kernel. Al introducir temporalmente un código esperado incorrecto en la copia de pruebas, la sonda rechaza el informe y no publica CSV; luego se restauran fuentes, se recompila y se repiten las dos series. El primer intento de ese control detectó reservas al construir su error y abortó por una aserción demasiado amplia; se corrigió para propagar el error antes de comprobar reservas del camino exitoso. No se modifica el criterio de aceptación de datos.

Reproducción: construir `cargo build --release -p pruebas_extremo_a_extremo --example latencia_reinyeccion`. Ejecutar dos veces el binario con permisos sobre uinput exclusivamente en el entorno de pruebas, redirigiendo cada stdout a un CSV nuevo. Validar con `python3 -B scripts/latencia_reinyeccion.py serie-1.csv serie-2.csv`. La sonda rechaza datos sobrantes, pérdidas, cambios de secuencia y plazos; el validador además verifica las 2080 filas, campos estrictos, reloj y orden. Nueve regresiones nuevas se ejecutan dentro de verificar; las ocho del primer PCM conservan el cálculo común de percentiles por rango más cercano, sin interpolación.
