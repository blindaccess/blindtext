# arquitectura de blindtext

Estándar vigente: `estandar-clean`, que reemplaza la skill de Rust por pedido del usuario. Escala del sistema: nivel 3; los recorridos nuevos siguen una adopción incremental con deuda congelada.

## quién lo usa

blindtext es un servicio de sesión. lo usa una persona ciega, por teclado y braille, sin mirar nada. no tiene ventana. su interfaz es voz, sonido y braille. todo error de diseño se oye.

## capas

de adentro hacia afuera:

- `domain`: modelo accesible propio: rol, estado, relación, objeto, foco, texto, presentación abstracta. sin entrada ni salida, sin d-bus.
- `accessible_mirror`: la copia en memoria de lo que dicen las aplicaciones, y las preguntas que se le hacen. recibe cambios con nombre y tarjetas enteras; no conoce d-bus ni at-spi. depende solo de `domain`.
- `application_layer`: casos de uso por flujo y puertos como traits.
- `messages`: único lugar con textos para el usuario, separado por módulo. depende de `domain`.
- `infrastructure_*`: un crate por tecnología, cada uno implementa puertos.
- `concurrency`: anillos sin bloqueos, contador de generación y arenas. sin dependencias. es uno de los dos lugares con `unsafe`, porque estas estructuras no se pueden escribir sin él. también el cálculo puro de percentiles y etapas de latencia (`concurrency::latencia`, sin `unsafe`), que usan `blindtext diagnostico latencia` y `latency_benchmark`; ver decisión 0052. y la política pura de espera del lazo del núcleo (`concurrency::PoliticaEspera`, sin `unsafe`): girar un rato acotado antes de dormir solo con actividad reciente; ver decisión 0056.
- `ffi_*`: enlaces con `unsafe` aislado hacia bibliotecas c y llamadas del kernel.
- `reader_loop`: el lazo del lector. es la presentación: recibe cada evento, le pregunta a las piezas y hace lo que dicen. habla con el teclado, la sesión, la voz y las aplicaciones por puertos. solo `applications.rs` elige quién trae las aplicaciones, y `architecture_tests/tests/reader_loop.rs` no deja que otro archivo nombre un adaptador.
- `startup_layer`: binario `blindtext`, única raíz de composición, con la línea de comandos, el armado y los diagnósticos.
- `architecture_tests`: lee `cargo metadata` y falla si una dependencia va en sentido contrario.

las reglas del lazo del lector pasan de a una de `reader_loop` a `application_layer`: cada pieza decide con lo que recibe como argumento y el lazo hace lo que ella dice. el orden y las reglas están en la decisión [0136](decisiones/0136-the-reader-loop-is-taken-apart.md). ya pasaron `waiting_speech`, lo que espera la voz, `continuous_reading`, leer todo, `selection_watch`, la selección, `progress_watch`, las barras de progreso, `live_regions`, las regiones vivas, `spoken_focus`, lo último que se dijo del foco, `typed_letters`, las letras que se escriben, `text_edits`, lo que se borra, se corta o se pega, `focus_questions`, cuándo volver a preguntar por el foco, `hidden_controls`, los controles que tapa un panel vacío, `focus_confirmation`, si un objeto tiene de verdad el foco, `desktop_notices`, los avisos del escritorio, `switcher_choice`, lo que se elige con Alt+Tab, `awaited_sound`, lo que todavía no empezó a oírse, y `prepared_windows`, la ventana que se prepara antes de su foco. el 30 de diciembre pasaron las de la decisión [0139](decisiones/0139-the-parts-that-left-the-loop.md): lo que escribe una terminal, el cursor de texto, la carga de una página, las teclas de bloqueo, lo que Control calló, las ventanas, el enlace marcado, lo que se dijo del foco, los cambios de una tabla y la espera del lazo. el 31, por la decisión [0140](decisiones/0140-the-orders-and-the-review-do-not-speak.md), las órdenes y la revisión pasaron a ser tipos propios dentro de `reader_loop`: reciben lo común en `Desk`, contestan con `Answer` y solo el lazo habla.

## workspace

```
Cargo.toml
interfaces/                   copia fija de los xml oficiales
crates/
  concurrency/
  domain/
  accessible_mirror/         espejo local: objetos, textos, relaciones y qué quedó viejo
  messages/
  application_layer/
  infrastructure_dbus/       cable d-bus propio: mensajes, autenticación, direcciones, conexión y lectura con descriptores
  infrastructure_atspi/      proxies generados, conexión y traducción de mensajes al espejo
  infrastructure_wayland/    monitor de teclado, localizador de puntero, portales
  infrastructure_input/    evdev, uinput
  infrastructure_audio/      pipewire, alsa, anillo, mezcla
  infrastructure_speech/        onnx, piper, kokoro, espeak, ssip, spiel
  infrastructure_voice_output/ une el motor de voz con la salida de sonido; es la voz que conoce el lazo
  infrastructure_acceleration/ detección de hardware y banco de selección
  infrastructure_system/    tiempo real, afinidad, pm qos, systemd, logind
  infrastructure_config/ toml, perfiles, diccionarios
  ffi_linux/                  dlopen de detección, ioctl de evdev, uinput y tty, mmap, sched_setattr, afinidad de cpu y tiempo de cpu del hilo, prctl, sockets unix con SCM_RIGHTS y poll, asignador contador
  ffi_onnxruntime/
  ffi_pipewire/
  ffi_alsa/
  ffi_xkbcommon/              mapa y estado XKB explícitos, biblioteca C confinada al hilo
  ffi_espeak/
  ffi_rhvoice/
  ffi_rubberband/             ajuste de tono mono en el hilo de voz
  reader_loop/                el lazo
  startup_layer/
  keyboard_capture/            prueba del canal con un proceso aparte; el lector no lo usa (ver r10)
  interface_generator/       herramienta que produce código desde xml
  latency_benchmark/             binario de medición
  architecture_tests/
  end_to_end_tests/
```

reglas de dependencia:

- `concurrency` no depende de ningún crate propio.
- `domain` no depende de ningún crate propio.
- `accessible_mirror` depende solo de `domain`.
- `messages` depende solo de `domain`.
- `application_layer` depende de `domain`, `accessible_mirror`, `messages` y `concurrency`.
- `infrastructure_*` depende de `application_layer`, `accessible_mirror`, `domain`, `concurrency` y de sus `ffi_*`.
- `infrastructure_*` no depende de otra infraestructura, salvo `infrastructure_atspi` y `infrastructure_wayland` sobre `infrastructure_dbus`, e `infrastructure_voice_output` sobre `infrastructure_audio` e `infrastructure_speech`.
- `reader_loop` depende de las capas internas y de `infrastructure_atspi`, que nombra un solo archivo.
- `startup_layer` compone todo con genéricos, sin contenedor. nadie depende de `startup_layer`.

## enlaces ffi permitidos por infraestructura

la prueba de capas aplica estos pares explícitos. cualquier enlace nuevo requiere justificar su tecnología aquí y actualizar la política; no hay permiso general a toda la familia ffi.

- aceleración: `ffi_linux` sólo para el `dlopen` que detecta bibliotecas sin enlazarlas.
- salida de voz: `ffi_pipewire`, para el flujo que suena.
- audio: `ffi_pipewire`, `ffi_alsa` y `ffi_linux` sólo para leer la política de planificación del hilo del callback desde ese mismo hilo.
- d-bus, entrada y sistema: cada uno puede usar `ffi_linux`.
- wayland: `ffi_linux` sólo para `eventfd` y `epoll` del servicio de entrada; la espera de los descriptores del monitor y la parada no agregan permisos de evdev/uinput ni dependen de otro adaptador.
- voz: `ffi_onnxruntime`, `ffi_espeak` y `ffi_rubberband` para ajustar el tono de Daniela en el trabajador, y `ffi_linux` sólo para abrir los archivos de una voz.
- preferencias: `ffi_linux` sólo para abrir su archivo. `read_regular` abre sin esperar y revisa lo que abrió, así un tubo puesto en lugar del archivo no traba el arranque.
- las demás infraestructuras no tienen permisos ffi hasta que se justifique un enlace concreto.

## puertos principales

todos en `application_layer`, con vocabulario del lector y no de la tecnología.

- `FuenteAccesible`: entrega eventos, objetos, texto, tablas, acciones.
- `EntradaTeclado`: teclas, capturas, modos.
- `LocalizadorPuntero`: qué hay debajo del mouse.
- `MotorVoz`: sintetiza en trozos y se puede cancelar.
- `SalidaAudio`: escribe muestras y corta al instante.
- `SalidaBraille`: escribe celdas y lee teclas.
- `SelectorDispositivo`: elige hardware para inferencia.
- `ConversorMatematica`: mathml a voz y braille.
- `AlmacenPreferencias`: lee y guarda perfiles.
- `RelojMonotonico`: marcas de tiempo.
- `RegistroLatencia`: marcas de cada etapa.

se usan genéricos con el concreto fijado en `startup_layer`. así no hay despacho dinámico en el camino rápido.

## hilos

- `hilo_entrada`: lee teclas. decide de inmediato si corta la voz.
- `hilo_bus`: lee el socket de accesibilidad. decodifica sin copiar y filtra antes de reservar memoria. es el lazo de `infrastructure_dbus` (`LazoDbus::lanzar`): dueño único del socket y de la tabla de pedidos, recibe órdenes y devuelve resultados por anillos, y entrega las señales a una función que no puede bloquear.
- `hilo_nucleo`: mantiene foco, ventana y modo, y decide qué se presenta. duerme en un solo punto (decisión 0050) y comparte cpu con los hilos que lo despiertan (voz, bus y entrada), para no despertar otra cpu ociosa en cada aviso (decisión 0056). el hilo de audio de pipewire no se fija.
- `hilo_consultas`: pedidos en lote por conexiones directas.
- `hilo_voz`: inferencia. puede haber más de uno.
- síntesis adelantada: la hace el mismo hilo de la voz neuronal cuando no tiene nada que decir (decisión 0121).
- `hilo_audio`: lo administra pipewire, en tiempo real.
- `hilo_braille`: salida y teclas de línea braille.

entre hilos solo hay anillos de un productor y un consumidor, con mensajes preasignados. nada de `Mutex` ni de reservar memoria en el camino rápido.

## flujo de una flecha en una lista

1. el usuario pulsa flecha abajo. la tecla la recibe la aplicación, y el lector la ve por el monitor de teclado.
2. `hilo_entrada` sube la generación y la voz anterior se corta en el próximo ciclo de audio.
3. la aplicación mueve el foco y emite `object:state-changed:focused`, con nombre y rol si pedimos propiedades.
4. `hilo_bus` decodifica sin copiar, descarta lo viejo y pasa la referencia al núcleo.
5. `hilo_nucleo` consulta el espejo. si falta algo, pide un lote y sigue.
6. `domain` arma los segmentos: ancestros nuevos, nombre, rol, estado, posición.
7. `messages` convierte a texto, y la normalización lo adapta al español.
8. se busca audio en la caché. si está, sale directo.
9. si no está, `hilo_voz` corre el codificador y el primer trozo del decodificador.
10. el audio entra al anillo y sale en el próximo ciclo de pipewire.
11. la voz neuronal adelanta la próxima línea en la dirección del movimiento.

## cachés

- fonemas por palabra.
- audio de frases cortas, en memoria.
- paquete prerenderizado por voz: letras, dígitos, signos, roles y estados. se genera al instalar la voz y se mapea a memoria.
- espejo del árbol por aplicación.

## objetivos de latencia

Los objetivos de diseño se ajustaron el 2026-12-23 con las mediciones de f01. El reparto por etapa está en [plan/latencia.md](plan/latencia.md).

Dos equipos dan las cifras. La VM de referencia usa cuatro CPU con tope de dos de un i5-1240P y una salida nula. La notebook física es un Core 2 Duo T5670 de 2007, más lento que cualquier equipo actual, así que sirve de cota.

- Tecla a corte de voz: 25 ms en percentil 95, un ciclo de audio incluido. Era 5 ms más un ciclo, pero ese valor solo mide la parte del lector. En la notebook, 18 ms de mediana.
- Tecla a eco: 30 ms en percentil 95. Era 15. La VM dio 22,6 y 26,9 según la cadencia ([series](mediciones/2026-12-13-echo-series/README.md)); la notebook, 23,0.
- Foco a primer audio con eSpeak: 30 ms en percentil 95, sin cambios. La VM dio 22,4 en 1.024 pulsaciones de Tab ([serie](mediciones/2026-12-14-reference-baseline/README.md#gtk3-dialog-tab-series)). La notebook no lo cumple: entre 59 y 88 ms.
- Orden a primer audio neuronal sin caché: 60 ms en percentil 95 al navegar, sin cambios, con la voz de navegación. Dio 57 en una línea y 21 en una letra ([medición](mediciones/2026-12-23-navigation-voice/README.md)). Daniela High no lo cumple en el procesador, donde empieza a los 92 a 100 ms de mediana, y ahí queda para la lectura continua. En una placa Iris Xe empieza a los 27 a 38 ms y también navega ([medición](mediciones/2026-12-24-daniela-first-sound/README.md)).
- Línea siguiente ya preparada: menos de 1 ms, medido ([síntesis adelantada](mediciones/2026-12-23-anticipated-lines/README.md)).
- Ciclo de audio: 256 muestras a 48 kHz, 5,3 ms. Era 64 a 128. En la notebook es el único sin errores ([medición](mediciones/2026-12-22-physical-laptop/README.md#quantum-f09022)).
- Memoria: menos de 300 MiB con una voz neuronal y menos de 100 con eSpeak. En la notebook, 287 MB con la voz de navegación y hasta 73 MB con eSpeak ([medición](mediciones/2026-12-22-physical-laptop/README.md#memory)). Con Daniela en la placa, el banco usó hasta 787 MB ([medición](mediciones/2026-12-24-iris-xe/README.md#start-and-memory)).
- Arranque hasta la primera palabra: 250 ms. Era 500. El mayor de doce arranques fue de 143 ms (medición).

Orca, con el mismo recorrido de encabezados en Firefox, tardó 214 ms de mediana contra 14,6 de BlindText ([comparación](mediciones/2026-12-14-reference-baseline/README.md#firefox-heading-jumps)).

## cómo se mide

- teclado virtual por `uinput` que marca la hora de cada pulsación con `CLOCK_MONOTONIC`.
- captura del monitor de la salida de pipewire que detecta la primera muestra no silenciosa.
- la diferencia es la latencia real de software. la latencia del conversor de audio se mide aparte con hardware real.
- cada etapa escribe marcas en un anillo propio. `blindtext diagnostico latencia` muestra percentiles.
- las pruebas fallan si un percentil empeora más que el margen acordado.

## fallas

un lector mudo deja al usuario sin computadora. por eso:

- todo pedido tiene plazo. una aplicación colgada nunca frena al lector.
- `panic = "abort"` y servicio con `Restart=always` y `WatchdogSec`.
- reinicio hasta primera palabra en medio segundo.
- si falla la voz neuronal, cae a espeak-ng. si falla pipewire, cae a alsa.
- todo fallo de voz se avisa con un sonido.
- el hilo de audio nunca espera a nadie.

## memoria

- pesos del modelo mapeados con páginas grandes y bloqueados en memoria.
- `mlockall` para los hilos de audio y núcleo.
- arenas por mensaje.
- calentamiento al arrancar: una inferencia de prueba, tocar las páginas y dejar los hilos listos.

## compilación

- perfil de lanzamiento: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `opt-level = 3`.
- optimización guiada por perfil en la fase final.
- símbolos separados para poder diagnosticar.
- después de compilar: `cargo clean`, como pide la regla global.

- Entrada y Wayland pueden usar ffi_xkbcommon para mapas XKB aportados explícitamente. Su biblioteca C/ciclo propios justifican el crate separado de ffi_linux; no se incorpora al helper privilegiado. No deriva el mapa activo de variables de entorno.
