# f01: línea base de medición

objetivo: medir cuánto tarda hoy orca, para saber si blindtext realmente gana.

crates: `banco_latencia`, `pruebas_extremo_a_extremo`.

depende de: f00.

terminado cuando: existe un informe con percentiles de orca en cada escenario, los objetivos de `docs/arquitectura.md` y el presupuesto de [latencia.md](latencia.md) se ajustaron con esos datos, cada etapa del lector escribe marcas y la compuerta de latencia corre en `scripts/verificar.sh`.

orden: esta fase no se hace entera antes que las demás. f01.026 a f01.032 van con el esqueleto andante (f11.028); orca se mide primero en los tres escenarios del hito 1 (f01.037) y el resto al llegar a cada hito.

cantidad de puntos: 37.

## puntos

- f01.001: escribir en `banco_latencia` un teclado virtual por `uinput` que marque cada pulsación con `CLOCK_MONOTONIC`.
- f01.002: escribir en `banco_latencia` una captura del monitor de pipewire que detecte la primera muestra no silenciosa con marca de tiempo.
- f01.003: validar el medidor con un generador de tono conocido.
- f01.004: calcular percentiles 50, 95 y 99 con al menos mil repeticiones por escenario.
- f01.005: definir el escenario tecla a corte de voz.
- f01.006: definir el escenario eco de carácter.
- f01.007: definir el escenario flecha en una lista gtk4.
- f01.008: definir el escenario tabulador en un diálogo gtk3.
- f01.009: definir el escenario flecha en un menú de firefox.
- f01.010: definir el escenario flecha en una página larga de chromium.
- f01.011: definir el escenario flecha en vscode con un archivo de 100.000 líneas.
- f01.012: definir el escenario lectura de línea en una terminal.
- f01.013: definir el escenario apertura de ventana nueva.
- f01.014: definir el escenario salida de reposo tras 10 segundos de silencio.
- f01.015: definir el escenario tormenta de eventos con una tabla de 10.000 filas.
- f01.016: correr todo con orca y speech dispatcher con espeak-ng.
- f01.017: correr todo con orca y spiel con piper si está disponible.
- f01.018: registrar cpu, memoria y versiones de cada corrida.
- f01.019: guardar los resultados en `docs/mediciones/` con fecha y equipo.
- f01.020: medir el costo aislado de un viaje d-bus en el bus de accesibilidad y por conexión directa.
- f01.021: medir cuántas llamadas d-bus hace orca en un cambio de foco, con `dbus-monitor` en el bus de accesibilidad.
- f01.022: medir el tiempo de despertar la salida de audio suspendida.
- f01.023: medir la latencia del conversor de audio en el equipo físico con un lazo físico o una alternativa accesible.
- f01.024: ajustar los objetivos de `docs/arquitectura.md` con estos datos.
- f01.025: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f01.026: Escribir el anillo de marcas de latencia detrás del puerto `RegistroLatencia`: cada marca lleva etapa, identificador de causa y hora de `CLOCK_MONOTONIC`; un anillo preasignado por hilo, sin reservar memoria ni bloquear. Medir el costo de una marca y dejarlo por debajo de 50 nanosegundos.
- f01.027: Propagar un identificador de causa (la tecla o el evento que originó la frase) por todas las etapas hasta el callback de audio, para atribuir cada milisegundo: evento recibido, evento filtrado, decisión, texto, orden de voz, primer PCM y primer cuadro entregado.
- f01.028: Crear `blindtext diagnostico latencia`: percentiles 50, 95, 99 y máximo por etapa y de punta a punta, una línea de texto por etapa y opción `--json`.
- f01.029: Mantener el presupuesto por etapa de [latencia.md](latencia.md): cada etapa con su crate dueño, su objetivo y el punto que la mide; reemplazar cada objetivo por el número medido en cuanto exista.
- f01.030: Escribir el banco sintético sin escritorio: una aplicación de prueba propia que emite eventos de at-spi por d-bus con marca de tiempo, para medir de evento a primer PCM en la máquina virtual sin gtk ni compositor, repetible y con salida de audio nula.
- f01.031: Agregar la compuerta de latencia a `scripts/verificar.sh`: corre el banco sintético y falla si el percentil 95 o el 99 de una etapa empeoran más que el margen respecto de la línea guardada en `docs/mediciones/linea-base.toml`.
- f01.032: Medir el ruido del propio medidor repitiendo diez veces la misma corrida, y fijar con ese dato el margen de la compuerta, para que no falle por azar ni deje pasar regresiones.
- f01.033: Repetir las mediciones en hardware físico x86_64 con salida de audio real, anotando gobernador de cpu, estados de reposo, kernel y versión de pipewire. Los números de la máquina virtual no cuentan como definitivos (riesgo r08).
- f01.034: Medir aparte la latencia que no es del lector: cuanto efectivo del grafo, demora informada por `pw_stream_get_time_n` y tipo de dispositivo (analógico, usb, hdmi, bluetooth).
- f01.035: Definir y medir el escenario de ráfaga: flecha sostenida a 30 teclas por segundo. Se mide la latencia del último foco, que la cola no crezca y cuántas síntesis se desperdician.
- f01.036: Definir y medir el escenario de escritura rápida: 12 caracteres por segundo con eco de carácter. Se mide el eco por tecla y que ningún eco llegue atrasado respecto de la tecla siguiente.
- f01.037: Medir a orca primero solo en los tres escenarios que definen el hito 1 (corte, eco de carácter y flecha en lista gtk4), para no frenar la ruta crítica; los demás escenarios se miden al llegar a su hito.


## Escenarios del hito 1

Los ejecuta [measure-milestone1.sh](../../scripts/measure-milestone1.sh)
en una sesión GNOME Wayland privada, con el teclado de Mutter y el
monitor del sumidero nulo. El reloj del emisor marca cada pulsación.
La [serie conservada](../mediciones/2026-11-17-hito1-orca.md) explica
cómo se atribuye el cuadro audible al evento.

- **f01.005. Corte de voz.** Una ventana GTK4 alterna dos botones
  con nombres largos. Cuando el lector está hablando uno de ellos,
  se envía la letra A. Se mide de la tecla al último cuadro de la
  voz anterior. La letra A permite la misma maniobra con ambos
  lectores. En la configuración probada, Control no interrumpía
  la locución de Orca.
- **f01.006. Eco de carácter.** Con el foco en una entrada GTK4,
  escribir un carácter cada 667 ms. Medir la tecla hasta el primer
  cuadro de su eco. [f01.036](#puntos) conserva el escenario
  independiente de escritura a 12 caracteres por segundo.
- **f01.007. Flecha en lista GTK4.** Dar foco a la primera de 40
  filas con nombre y pulsar flecha abajo cada 5 s. Medir hasta
  el primer cuadro del anuncio de la fila siguiente. En la serie
  histórica el grabador distingue ese cuadro con Orca. BlindText
  usa su marca interna cuando la voz continua no deja silencio
  entre filas.

[gate-milestone1.py](../../scripts/gate-milestone1.py) vuelve a
calcular p50 y p95 a partir de las series guardadas.
