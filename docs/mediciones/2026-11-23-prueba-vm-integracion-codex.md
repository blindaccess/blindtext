# Prueba en la VM de la integración de la rama codex

Fecha: 2026-11-23. Base probada: `claude` en `43dbbe1` (rama `deepseek`), que ya incluye los 54
commits de `codex`: voz Piper «Daniela» con ONNX Runtime (`ffi_onnxruntime`,
`infraestructura_voz`), normalización f15 y la espera sin sondeo de 5 ms de f09.040 en
`enviar_pcm`. VM 201, Debian 13.7, 3 GiB, cuatro vCPU; acceso directo `blindtext@vm`.

## Compuerta completa en Linux

`scripts/vm.sh sincronizar` y después, dentro de la copia de la VM con su propio `git init`:

```sh
BLINDTEXT_EMITIR_EVIDENCIA_LINUX=$HOME/evidencia-deepseek.json scripts/verificar.sh --json
```

Resultado: **8 de 8 pasos** (formato, clippy, arquitectura, pruebas, audit, deny, duplicación y
latencia), repetido al final sobre la punta que incluye el ajuste de las sondas (`fa386db`); el
manifiesto de 887 fuentes incluye esos dos guiones ya corregidos. La evidencia se emitió para
**887 fuentes** y quedó en
`$HOME/evidencia-deepseek.json` de la VM; se copió a la Mac en `~/Downloads/evidencia-deepseek.json`
y no se commitea. En la Mac la misma compuerta había dado 8 de 9, con la de pruebas salteada por
los casos nativos.

## Los siete casos nativos

Los siete binarios de prueba que la Mac saltea se ejecutaron y pasaron en la VM:

- `infraestructura_dbus/tests/bus_real.rs`: 15 aprobadas (bus privado por ruta y abstracto, ping,
  machine id, cierre con pendientes, cien pedidos, señales, el lazo entrega los cambios de
  propietario).
- `infraestructura_dbus/tests/lazo_local.rs`: 12 aprobadas (detención, señales en el hilo del
  llamador, cancelación, soltar el hilo o el cliente).
- `infraestructura_atspi/tests/servicio_sin_cache.rs`: 9 aprobadas.
- `infraestructura_atspi/tests/desregistro.rs`: 4 aprobadas.
- `infraestructura_atspi/tests/sesion_lote.rs`: 3 aprobadas.
- `infraestructura_atspi/tests/reservas_lote.rs`: 1 aprobada.
- `infraestructura_atspi/tests/reconexion.rs`: 1 aprobada.

## Punta a punta estricta del lector

`scripts/pruebas-extremo-a-extremo.sh` con el binario en release, tres corridas por tecla:

- con Insert: 3 de 3 coinciden con el esperado (17 frases);
- con Bloq Mayús (`--tecla-lector caps`): 3 de 3 coinciden (19 frases).

Una corrida de Insert se repitió porque el teclado virtual de RemoteDesktop no abrió en el primer
intento, como ya está documentado. La compuerta de latencia del verificador pasó en la misma
corrida (paso 8), así que f09.040 y f15 no movieron la latencia del foco fuera de la línea base.

## Sondas nativas de Piper y ONNX Runtime

Artefactos preparados con los guiones del repo:

- rueda oficial `onnxruntime-1.31.1-cp313-cp313-manylinux_2_28_x86_64.whl`, SHA-256 verificado, y
  `scripts/extraer-onnx-runtime.py` → `~/ort-1.31.1/libonnxruntime.so.1.31.1`;
- las tres cabeceras del tag v1.31.1 con sus SHA-256 documentados;
- `scripts/instalar-daniela.sh` (114 MB, sumas verificadas) y `scripts/partir-daniela.py` dentro
  de un entorno de Python 3.13 con las ruedas fijadas → `transmision/{encoder,decoder}.onnx`.

`scripts/sondas-piper-debian.sh <lib> <voz> <cabeceras>`: **los cuatro pasos aprobados** (ABI,
modelo Loop, corte de una inferencia, inferencia de Daniela High).

### Ajuste necesario en la comprobación de ABI

Con las cabeceras fijadas de 1.31.1, gcc de Debian rechaza `comprobar.c` por un aviso *pedantic*
de la propia cabecera: `OrtDeviceEpIncompatibility_UNKNOWN = 1 << 31` no es una expresión constante
entera en C17. No es un defecto de nuestro archivo; en la Mac (clang) no aparecía. Se agregó
`-Wno-error=pedantic` en `scripts/sondas-piper-debian.sh` y en `scripts/preparar-daniela-ort.py`,
con el motivo escrito al lado. Con eso el ABI se comprueba igual y el resto de los avisos siguen
siendo errores.

## Políticas de memoria y smaps

Con los grafos ORT (`scripts/preparar-daniela-ort.py`, encoder 57 576 136 B y decoder 57 446 008 B)
y el ejemplo `comprobar_codificador_piper`, en los cuatro casos la sonda terminó con 64/48/40
cuadros a 0,5×/1×/2×:

- `normal`: pasa. Límite de memoria fija del proceso 8 MiB; `Locked` 0; `AnonHugePages` hasta
  124 928 KiB (el kernel usa páginas enormes transparentes igual).
- `grandes`: pasa.
- `bloqueada`: **falla con `ENOMEM` con el límite de 8 MiB por omisión**; con
  `ulimit -l unlimited` (vía `sudo prlimit --memlock=unlimited`) pasa, con `Locked` 112 328 KiB.
- `grandes-bloqueadas`: pasa con el límite subido; `AnonHugePages` 122 880 KiB y `Locked`
  112 328 KiB, que es el tamaño de los dos grafos (115 022 184 B) más el redondeo a páginas.

Muestreo de `/proc/PID/smaps` durante la inferencia: 74 muestras por corrida, cada 100 ms. La
memoria disponible no bajó de 2,5 GiB en ningún ensayo.

## Salida de audio por el sumidero privado

`scripts/sonda-piper-salida-nula.py` con «Sí.»: el flujo se enlazó al sumidero, el grafo corrió a
48 kHz y el monitor dejó **819 200 bytes** de PCM con señal finita en FL y FR
(`pcm_finito_y_con_senial=si`, 9 216 muestras aceptadas y copiadas). La evidencia quedó en
`~/evidencia-piper-salida/` de la VM (PCM, grafo antes y después, registro del reloj). Antes hubo
que compilar el ejemplo con
`cargo build --locked --release -p pruebas_extremo_a_extremo --example piper_salida_nula`, porque
la compuerta no lo deja construido.

## Calibración Linux del costo de normalización (f15.024)

`cargo run --release -p pruebas_extremo_a_extremo --example costo_normalizacion --
/tmp/normalizacion.csv` y la serie ampliada, 1000 muestras por caso, sin latencia de lector:

- simple: p50 885 ns, p95 941 ns, p99 1172 ns;
- formatos: p50 1197, p95 1249, p99 1695;
- identificadores: p50 1248, p95 1318, p99 1885;
- unidades: p50 359, p95 401, p99 617;
- importes: p50 245, p95 261, p99 374.

El control vacío da 22 ns de p50. Con eso, el costo por frase de la normalización queda por debajo
de 2 µs de p99 en el peor caso, muy lejos del presupuesto E4 de la compuerta; sirve como línea base
para conectar f15.024 a la compuerta.

## Qué no se pudo correr

- El ensayo de páginas y memoria con la voz completa por tramos (encoder y decoder en el mismo
  proceso con el trabajador de voz real) no se hizo: las políticas se probaron con el ejemplo del
  codificador. Queda como pendiente el mismo ensayo sobre el recorrido de producción.
- No se tocó la captura estéreo del monitor con el lector real (`b36bf88`): esta prueba cubre la
  sonda de Daniela, no el lector en PipeWire.
- La comparación de señales y las mediciones de latencia en reposo siguen pendientes de revisión,
  como ya estaban anotadas para Claude.

## Estado al cerrar

`cargo clean` en la Mac y en la VM; `target` ausente en las dos. Sin procesos propios colgados
(gnome-shell, chromium, ORT, cargo) al terminar. Los artefactos de la VM (`~/ort-1.31.1`,
`~/ort-cabeceras`, `~/venv-daniela`, `~/daniela-ort`, la voz en `~/.local/share/blindtext/voces`)
se conservan para repetir las sondas sin volver a descargar 140 MB.

## Pruebas pendientes, 2026-11-23 tarde

### Memoria y páginas con Daniela completa por tramos

Recorrido usado: `banco_piper`, que es el más cercano a producción — codificador y
`DecodificadorPiper` por tramos con `FlujoTramosPiper`, los mismos tipos que usa el lector. Se le
agregó la opción `--politica normal|grandes|bloqueada|grandes-bloqueadas` (antes fijaba `Normal`),
que es la misma política para los dos grafos. Tres repeticiones por frase (corto «sí.», medio «la
ventana está abierta.», largo de tres oraciones), descartando la primera pasada de calentamiento.

Con los dos grafos ORT de Daniela (encoder 57 576 136 B y decoder 57 446 008 B), muestreando
`/proc/PID/smaps` y los contadores de fallos de página cada 100 ms:

- `normal`: termina; Rss máximo 193 468 KiB, `AnonHugePages` 157 696 KiB, `Locked` 0; fallos
  posteriores a la primera muestra: 1 menor y 3 277 mayores (arranque en frío).
- `grandes`: termina; Rss 192 152 KiB, `AnonHugePages` 157 696 KiB, `Locked` 0, sin fallos nuevos.
- `grandes-bloqueadas`: termina con `prlimit --memlock=unlimited`; Rss 193 732 KiB,
  `AnonHugePages` 155 648 KiB, `Locked` 112 328 KiB, sin fallos nuevos.
- `bloqueada`: con el límite de 8 MiB de Debian **falla al arrancar** con
  `mlock del modelo ORT: Cannot allocate memory (os error 12)`; con
  `prlimit --memlock=unlimited` termina, con `Locked` 112 328 KiB y Rss 193 668 KiB.

Los tiempos salen iguales con las cuatro políticas (p50 de dos repeticiones útiles):

- corto: primer PCM 68-69 ms, factor de tiempo real 1,95-2,15×;
- medio: primer PCM 79-82 ms, 2,34-2,42×;
- largo: primer PCM 112-125 ms, 2,43-2,51×.

Frente al ensayo anterior, que usaba solo el ejemplo del codificador, los cambios son los
esperados: `Locked` es el mismo (112 328 KiB, los dos grafos), `AnonHugePages` sube de 122 880 a
155-157 mil KiB y el Rss llega a 193 MiB, porque ahora corren el flujo de tramos y el PCM de la
frase larga a la vez. El dato para el ojo: en esta VM de cuatro vCPU el recorrido completo tarda
entre 2 y 2,5 veces la duración del audio. Es la cifra de la VM; falta medirlo en la PC del
usuario, donde el número decide si Piper puede hablar en tiempo real.

### Captura estéreo del monitor con el lector real

`scripts/medir-texto.sh --comando lector --modo atajos` con el binario en release: sesión aislada,
gnome-shell headless, una aplicación GTK4 de prueba, el lector real y `grabador-sumidero.py`
grabando el sumidero nulo. 52,65 s de PCM estéreo f32 a 48 kHz (20 217 856 bytes).

- FL y FR traen señal (rms 0,0692, máximo 1,0077, 57,7 % de muestras distintas de cero).
- Los dos canales son **idénticos**: diferencia absoluta máxima 0,000000000 y cero muestras
  distintas, que es el reparto de mono a los dos canales de la decisión 0069.
- Con ventanas de 20 ms y umbral de -60 dBFS hay 20,5 s de silencio en total y **seis silencios de
  0,3 s o más**, todos entre dos pasos del escenario, nunca dentro de una frase: 1,10 s (antes del
  primer paso), 8,96 s (`cortar-decirtodo` → `donde-estoy-texto`), 16,46 s (`ir-a-entrada` →
  `ir-a-lista`), 36,00 s (`ir-a-casilla-3` → `donde-estoy-casilla`), 42,04 s (`volver-al-texto` →
  `salir`) y 44,58 s (después de `salir`, el cierre). Los huecos de 30 ms dentro de una frase son
  paradas normales entre palabras.
- No hubo cortes: la señal de cada frase es continua y el único corte es el del cierre.

Muestra de 6 s (16,7 s a 22,7 s del crudo, dos canales, 48 kHz, 16 bits) para escuchar:
`~/Downloads/blindtext-estereo-lector.wav` de la Mac. No va al repositorio.

`banco_piper` cambió para aceptar `--politica`, así que la compuerta se repitió sobre este tip:
**8 de 8 en la VM** con evidencia nueva en `~/Downloads/evidencia-deepseek.json` (887 fuentes,
incluido el ejemplo del banco) y **8 aprobadas, 0 fallidas y 1 salteada en la Mac**.

## Daniela entrecortada por el sumidero (2026-11-23, tarde)

### Qué se midió

Con `scripts/sonda-piper-salida-nula.py` y una sola oración larga, y con un diagnóstico temporal en
el ejemplo `piper_salida_nula` (variable `BLINDTEXT_DIAG_TRAMOS`, quitado después de medir):

- cada tramo que entrega `FlujoTramosPiper` trae **1024 muestras**, que a 22 050 Hz son **46,4 ms**
  de audio;
- el tiempo de pared entre tramos se estabiliza en **unos 111 ms**;
- o sea que en esta VM el decodificador por tramos produce a **~0,42 veces el tiempo real**.

El anillo de la sonda (`crear_flujo_audio::<64>(16)`) guarda 16 bloques de 64 muestras = 1024
muestras a 48 kHz, unos **21 ms**: nunca alcanza para un adelanto. Con la producción por debajo del
tiempo real el sumidero se queda sin datos y suena por tramos: medido en el monitor, **tramos de
habla de 60 ms de mediana y silencios de 40 ms** (190 y 191 tramos en 23,2 s; 7 y 8 en la captura
corta). No es el ritmo de entrega de la sonda —escribe todo lo que el decodificador le da y el
anillo no se llena— sino la velocidad del decodificador en esta VM.

### Lo que se arregló

- El plazo de la sonda era fijo de 15 s (`PLAZO_PCM`), así que una frase de más de 15 s de audio se
  cortaba con `piper.sonda_plazo_pcm`. Ahora hay un **plazo sin progreso de 5 s** que se renueva con
  cada bloque aceptado o copiado: una frase larga termina, y un atasco de verdad sigue fallando.
  Con eso la oración larga termina: `muestras_aceptadas=199936 muestras_copiadas=199936
  pcm_finito_y_con_senial=si`.
- El grabador exigía un cierre estricto sin ningún byte sobrante; un resto menor que un cuadro es
  normal al cortar una captura viva. Ahora se descarta y el resumen informa `tamano_resto`, pero se
  sigue fallando si no llegó la señal de parar, si no avisó `listo`, si pw-cat no cerró con TERM o
  si se fue solo antes.

### Lo que queda abierto

- La sonda todavía termina con «el grabador terminó sin confirmar un cierre completo» cuando la
  frase es larga, con `tamano_resto=0`: el cierre estricto del grabador falla por otra de sus
  condiciones (seguía grabando, avisó, o el estado de pw-cat) y hay que verlo con su registro aparte.
  La sonda del ejemplo sí completa y deja PCM válido en el monitor.
- **La continuidad no se puede lograr en esta VM**: con 0,42× de tiempo real ningún adelanto
  alcanza. El lector con Daniela va a andar bien solo donde la síntesis supere el tiempo real; en la
  VM de cuatro vCPU no. Hay que medirlo en la PC del usuario, que es donde el lector va a correr.
- No quedó una prueba automática de los huecos: en la VM fallaría siempre por la velocidad del
  procesador y en un anfitrión rápido no se puede forzar el atasco sin instrumentar el decodificador.
  Queda como deuda con lo medido acá como referencia.

Muestra de 6 s de la salida por el sumidero (donde se oyen los huecos):
`~/Downloads/blindtext-daniela-sumidero.wav`. No va al repositorio.

## Pedido 6: el nombre de los resultados de la vista general

Medido antes (en `docs/pruebas/2026-11-21-vista-general-y-omnibus.md`): los resultados de la
búsqueda del shell son objetos de rol botón (AT-SPI 43) con **nombre vacío y un hijo**, y el lector
dice solo «botón» porque arma la frase con el rol cuando no hay nombre. Hoy se intentó volver a
capturar la vista general con la búsqueda escrita para ver el nombre del hijo, y el volcado
`diagnostico arbol --vivo` con la vista abierta salió vacío en las corridas de la sesión headless
(el teclado virtual abre a veces y el árbol del shell no llegó a volcarse). No se tocó código.

Para resolverlo hace falta que el nombre del hijo esté en el espejo cuando llega el foco al botón:
el lote de foco hoy no pide hijos del objeto enfocado, así que la regla «un botón sin nombre toma
el de su hijo único» (o su `labelled-by`) necesita un pedido más en el lote, fuera del primer
tiempo, con la prueba de dominio y la de la ruta. Es el mismo camino que la decisión 0070 dejó
abierto para el nombre del panel.
