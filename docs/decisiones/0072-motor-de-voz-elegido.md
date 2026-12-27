# 0072: el lector elige su motor de voz, y Daniela es una opción

## contexto

La voz neuronal Daniela (Piper + ONNX Runtime) ya sintetiza con su prueba nativa en la VM
(`docs/mediciones/2026-11-23-tramos-daniela-vm/`) y el usuario pidió que el lector real pueda
hablar con ella. Hasta ahora el lector arma siempre `Espeak`, y los artefactos de Daniela (la
biblioteca de ONNX y la voz) viven fuera del proyecto.

## decisión

- Hay una preferencia nueva, `voz`, con dos valores: `espeak` (por omisión) y `daniela`. Se lee de
  `~/.config/blindtext/config.toml`, se pisa con `--voz` y aparece en `blindtext config ver`,
  `poner` y `lista` como las demás (decisión 0062). En `dominio` es `VozLector`.
- Las rutas de Daniela son opciones del lector, no claves del archivo: `--onnxruntime` (la
  biblioteca de ONNX) y `--voces` (la carpeta de la voz). Sin ellas se usan las del paquete:
  `~/.local/lib/blindtext/libonnxruntime.so` y
  `~/.local/share/blindtext/voces/es_AR-daniela-high`. Las valida `dominio::RutaVoz`: absolutas, no
  vacías, sin NUL y de hasta 4096 bytes.
- `--hilos-daniela` elige los hilos de inferencia; cero deja los dos de por omisión, que son los
  que no le quitan turno al audio en una máquina de pocos núcleos (medición del 2026-11-23).
- El motor elegido es `infraestructura_voz::MotorLector`, un enum que delega `MotorVoz` y el
  corte (`ControlDeVoz`, `CorteInmediato`); no hay despacho dinámico en el camino rápido. Los
  errores de Daniela se traducen a `ErrorMotorVoz`: la cola llena y el texto largo conservan su
  significado y el resto es motor caído.
- Si se pide Daniela y no se puede montar (falta la biblioteca, la voz o falla ONNX), el lector
  vuelve a eSpeak y el saludo lo dice: «Lector activo. Daniela no está disponible: el lector habla
  con eSpeak.». Nunca se queda mudo por la voz.
- El motor de Daniela numera sus órdenes como eSpeak (`ultima_orden`), despierta al hilo que
  espera el PCM al publicar y, al cortar, avanza la generación *y* descarta el PCM que quedó en el
  anillo: sin eso el corte se oiría hasta tres segundos tarde (el anillo guarda 65 536 muestras).
  `Prioridad::Interrumpir` corta igual desde el mismo motor, que es el camino de `decir`.
- Los informes de eSpeak (bloques y horas por orden) quedan en cero con Daniela, que no publica
  bloques identificados.
- «Decir todo» pide la línea siguiente cuando la anterior empieza a sonar (`tomar_nueva_orden`).
  Daniela publica la posición en el anillo de la primera muestra de cada orden y el lazo la da por
  empezada recién cuando la lee: avisar al escribirla adelantaba dos líneas y movía el cursor más
  allá de lo que se había oído (revisión de Claude, 2026-11-23).
- Concurrencia (revisión de Claude): el trabajador en reposo espera sin sondeo (`park`), y si un
  corte por la tecla avanzó la generación, `iniciar` descarta el PCM viejo antes de mandar la frase
  nueva, para no tirar después su comienzo.
- Dos hilos de inferencia por omisión (`--hilos-daniela`) y tramos 2/64/128: con todos los
  núcleos el hilo de audio se queda sin turno y la voz se corta (medición del 2026-11-23).

## consecuencias

- El lector real puede hablar con Daniela sin tocar código: `voz = "daniela"` en el archivo, o
  `--voz daniela`, y las rutas del paquete o las de las opciones.
- El paquete de Debian (tarea pendiente) tiene que instalar la biblioteca y la voz en esas rutas, y
  ofrecer `voz = "daniela"` al instalar.
- Probado el 2026-11-23 en la VM: la prueba de punta a punta estricta con `--voz daniela`
  (`scripts/pruebas-extremo-a-extremo.sh --voz daniela`, que pone la preferencia en la sesión
  aislada) da las mismas 17 frases que con eSpeak, dos corridas seguidas; el monitor del sumidero
  no tiene ningún silencio de 1 ms o más dentro de una frase.
- Queda pendiente medir la latencia del lector real con Daniela contra eSpeak (f12.040): por el
  banco, el primer PCM de Daniela es de 95 a 130 ms, contra unos 10 ms de eSpeak.
