# decisiones de diseño

cada decisión dice qué se eligió, por qué, qué se descartó y qué se pierde. si una medición contradice una decisión, se cambia la decisión y se anota acá. ninguna decisión de rendimiento se considera firme hasta tener el número medido en el equipo real.

## d01: plataforma

- se elige: linux de 64 bits con glibc. objetivo principal `x86_64-unknown-linux-gnu`. también `aarch64-unknown-linux-gnu`, porque la máquina virtual en la mac del usuario es arm de 64 bits.
- BlindText fija Rust 1.101.0 desde el 2026-12-31 en `rust-toolchain.toml`. El generador de emojis usa rustfmt desde ese mismo directorio. El mínimo declarado del workspace y de Clippy es 1.101. [Notas de Rust 1.101.0](https://github.com/rust-lang/rust/releases/tag/1.101.0).
- base `x86-64-v3` para el binario. avx-512, vnni y amx los usa cada biblioteca con detección en tiempo de ejecución.
- por qué glibc: los controladores de intel, amd y nvidia se cargan con `dlopen` y exigen glibc.
- se descarta: 32 bits en cualquier forma, y musl.
- qué se pierde: equipos sin avx2 y sin avx en x86_64 quedan fuera del binario principal.

## d02: sin tokio ni runtime asíncrono

- se elige: hilos dedicados, anillos sin bloqueos y un lazo propio sobre `epoll`, `eventfd` y `timerfd`.
- por qué: el pedido es sin frameworks y con mínima latencia. un hilo que duerme en su descriptor despierta directo, sin pasar por un planificador de tareas en espacio de usuario.
- esto rompe un punto de la skill `rust-clean`, que pide `tokio` para asincronía. la skill permite romper una regla con motivo explícito, y este es: la orden directa del usuario y el camino de audio. la regla de cancelación y plazos sigue vigente con implementación propia.
- se descarta: `tokio`, `smol`, `async-io`.
- qué se pierde: la comodidad de `async fn`, y hay que escribir a mano plazos y cancelación.

## d03: cliente d-bus propio

- se elige: implementación propia del cable d-bus en `infraestructura_dbus`, con lectura sin copias y filtrado antes de reservar memoria.
- por qué: es el camino más caliente del lector, y el protocolo es estable y chico.
- se usa `zbus` y `atspi` solo como `dev-dependencies`, de oráculo en pruebas diferenciales.
- compuerta: si en la fase 2 el cliente propio no mejora a `zbus` de forma medible, se vuelve a `zbus` y se anota.
- resultado de la compuerta, 2026-12-14: se queda el cliente propio. En el mismo hilo hace un `Ping` al bus en 19,4 µs de mediana contra 24,0 µs de `zbus` 6.6, y unos 22 % más de viajes por segundo; el decodificador coincide con `zbus` en mensajes grabados y al azar. Además `zbus` necesita un runtime asíncrono que d02 descarta para el lector. El lazo con su hilo propio suma unos 15 µs por viaje por los dos pasos entre hilos, un costo de la arquitectura de hilos que queda anotado ([medición](mediciones/2026-12-14-zbus-round-trips/README.md), diferencial).
- qué se pierde: una biblioteca mantenida por otros. hay que cubrir autenticación, paso de descriptores y validación.

## d04: interfaces generadas desde xml

- se elige: copia fija de los xml oficiales en `interfaces/` y un generador que produce código rust revisado en el repositorio.
- por qué: `devel-docs/roadmap.rst` pide que los xml sean la fuente de verdad, y escribir firmas a mano es donde nacen los errores.
- se descarta: macros de procedimiento en tiempo de compilación, por tiempos de compilación y para que el código generado se pueda leer.

## d05: cuatro atajos contra la latencia de at-spi

el protocolo es por consulta y conversador, como dice `devel-docs/architecture.rst`. blindtext lo esquiva así, en orden de prioridad:

1. propiedades dentro del evento: descartado por ahora. at-spi las entrega solo por señal, y volver a registrar con la aplicación abierta tampoco dio resultado, medido el 2026-11-02. queda como aporte upstream.
2. espejo local por aplicación, alimentado por `Cache.GetItems` y eventos.
3. pedidos en lote por conexión directa, sin esperar respuesta entre uno y otro.
4. consulta suelta solo como último recurso, y siempre con plazo.

la conexión directa solo existe en atk-adaptor. gtk4 y qt pasan por el bus.

## d06: teclado en tres vías

1. `org.freedesktop.a11y.KeyboardMonitor`, en gnome, kde y niri.
2. `evdev` más `uinput` en un proceso aparte, donde el compositor no tenga el monitor.
3. `DeviceEventController`, solo en x11, al final del plan.

además, opción de lectura pasiva de `evdev` solo para cortar la voz más rápido. queda apagada por defecto por el riesgo de privacidad.

## d07: nombre del monitor de teclado

- gnome y kde solo aceptan al dueño de `org.gnome.Orca.KeyboardMonitor`.
- se elige: reclamar ese nombre mientras orca no corre, como medida de transición documentada, y proponer upstream un nombre general en la fase de aportes.
- qué se pierde: si upstream cambia el chequeo, hay que adaptar. el respaldo `evdev` cubre ese caso.

## d08: chromium y electron

- chromium activa el árbol completo solo si ve un proceso llamado `orca`.
- se elige: lanzar blindtext con un argumento de línea de comandos que sea exactamente `orca`, por ejemplo `blindtext --compatibilidad orca`. con eso `IsOrcaProcess` da verdadero sin tocar `comm`.
- además, configurar `--force-renderer-accessibility` en vscode por `argv.json`.
- después: proponer a chromium una detección general.
- se descarta: renombrar el binario a `orca` como único método, porque rompe la instalación conjunta con orca.

## d09: voz

- se elige: un puerto `MotorVoz` con dos clases de adaptador. directo en proceso para neuronal y espeak-ng; externo para speech dispatcher y spiel.
- por qué: los motores externos agregan saltos de proceso. sirven para tener todos los motores, pero no para el camino rápido.

## d10: voz inicial

- voz neuronal: `es_AR-daniela-high` de piper, partida en codificador y decodificador para transmitir por partes.
- respaldo y alta velocidad: espeak-ng en proceso.
- segunda línea a evaluar: kokoro `ef_dora` y supertonic 3, este último archivado.
- la selección final depende de la medición y de la escucha del usuario.

## d11: enlace con onnx runtime

- se elige: enlace mínimo propio a la api c en `ffi_onnxruntime`, con carga dinámica.
- por qué: el pedido es usar bibliotecas nativas sin capas, y el crate `ort` sigue en candidato, 2.0.0-rc.15.
- qué se pierde: hay que mantener el enlace al subir de versión. `ort` queda como referencia.

## d12: motor de inferencia elegido por medición

- se elige: un banco interno que mide cada combinación de voz y dispositivo en el equipo real y guarda el ganador.
- criterio: menor percentil 99 de primer audio, entre los que superan el tiempo real con margen.
- por qué: la latencia de frases cortas no sigue a la potencia. una gpu dormida puede perder contra la cpu.

## d13: audio

- pipewire nativo con `PW_STREAM_FLAG_RT_PROCESS`, y alsa directo como respaldo.
- anillo sin bloqueos, número de generación para el corte, y salida despierta mientras el lector esté activo.
- mezcla interna de voz y sonidos.

## d14: braille

- brlapi con enlace mínimo, y liblouis en `ffi_louis`.
- se integra el descriptor de `brlapi_getFileDescriptor` al lazo de eventos.

## d15: matemática

- mathcat como dependencia directa de rust. el mathml se reconstruye del árbol como hace orca.

## d16: preferencias sin interfaz gráfica

- se elige: modo de preferencias hablado dentro del propio lector, más archivos toml y comando `blindtext config`.
- por qué: funciona en cualquier compositor, en la pantalla de inicio de sesión y en la consola, sin toolkit gráfico.
- se descarta por ahora: gtk o qt. queda como opción futura.

## d17: extensiones

- primero una api d-bus de control, equivalente a `org.gnome.Orca1.Service`.
- sin plugins dentro del proceso, para proteger el camino rápido.

## d18: seguridad

- la captura de teclado por `evdev` corre en un proceso aparte con el mínimo de permisos.
- nunca se habla ni se registra el contenido de `ATSPI_ROLE_PASSWORD_TEXT`.
- los registros no guardan teclas por defecto.
- las voces se descargan con suma de verificación fija.

## d19: licencia

- se elige: gpl-3.0-or-later.
- por qué: enlazar espeak-ng en proceso lo exige.
- nota: si se distribuye con bibliotecas cerradas como cuda, hace falta una excepción de enlace. para uso propio no afecta.
- orca es lgpl: se lee para entender el comportamiento, y su código no se copia.

## d20: consola de texto

- se incluye un modo consola con `/dev/vcsu`, `/dev/softsynthu` y las mismas voces. permite usar la computadora antes del escritorio.

## d21: wayland primero

- todo se diseña y prueba primero en wayland. x11 entra al final como respaldo, solo si hace falta.

## d22: newton

- el espejo local ya es compatible con la idea de newton. cuando el protocolo se cierre, entra como otra fuente detrás del puerto `FuenteAccesible`.

## d23: capas

- workspace por capas según la skill: `dominio`, `aplicacion`, `infraestructura_*`, `presentacion`, `arranque`, `pruebas_arquitectura`.
- `infraestructura` se parte en un crate por tecnología: la skill pide una implementación por tecnología, y el tamaño lo justifica.
- `unsafe` solo en `concurrencia` y en crates `ffi_*`, con comentario de la invariante. el resto lleva `#![forbid(unsafe_code)]`. `concurrencia` existe porque un anillo sin bloqueos no se puede escribir sin `unsafe`, y `ffi_linux` junta los `ioctl` y llamadas del kernel.
- en los lints del workspace `unsafe_code` va en `deny` y no en `forbid`, porque `forbid` no se puede anular con `allow` y `concurrencia` y los `ffi_*` no compilarían. por eso: `deny` en el workspace, `#![forbid(unsafe_code)]` en cada crate seguro y `#![allow(unsafe_code)]` solo en las excepciones.
- nombres en español, sin tildes en identificadores. mensajes en un solo crate.

## d24: paridad medida contra orca

- orca tiene `output_recorder.py`, que graba lo presentado en formato jsonl. se usa como oráculo: mismo escenario con los dos lectores, y se comparan las salidas.

## d25: dependencias permitidas

- producción: `thiserror`, `anyhow` solo en `arranque`, `serde`, `toml`, `clap`, `tracing`, `rustix`, `mathcat`.
- solo pruebas: `proptest`, `zbus`, `atspi`, `criterion`.
- cada dependencia nueva necesita motivo escrito. `cargo audit` y `cargo deny check` limpios.
- `tracing` queda fuera del camino rápido. ahí se usa un anillo propio de marcas de tiempo.

## d26: medir antes de optimizar

- la primera tarea técnica es medir a orca con speech dispatcher como línea base.
- todo objetivo de `docs/arquitectura.md` es un objetivo de diseño hasta que exista medición.

## d27: aplicación sin caché

- Se eligió: si `Cache.GetItems` falla, vence o la respuesta no entra en el búfer (512 KiB; 1 MiB desde la [0104](decisiones/0104-bufer-de-getitems-a-un-mib.md)), la aplicación queda registrada en el espejo sin caché. Sus eventos siguen pasando el filtro de cabecera y sus objetos se completan a pedido con el lote de foco. No se vuelve a pedir `GetItems` hasta que la aplicación mande `Cache.Ready`.
- Por qué: desde el 2026-11-05 el servicio descarta por cabecera los eventos de aplicaciones que el espejo no conoce. Si una aplicación con caché grande (un navegador con una página enorme; gnome-shell ya ocupa entre 77 % y 84 % del búfer) se sacara del espejo al fallar la carga, quedaría muda.
- Se descarta por ahora: agrandar el búfer y reintentar. Necesita un búfer por pedido más grande en `LazoDbus` y medir cuánto ocupan las páginas reales de Firefox y Chromium (f06.014). Se revisa con esa medición.
- Qué se pierde: en esas aplicaciones el primer foco sobre cada objeto cuesta un lote por d-bus en vez de cero viajes.

## d28: claves de gsettings de accesibilidad

- El instalador de Debian aplica [la decisión 0092](decisiones/0092-accesibilidad-de-gnome-en-la-cuenta.md).
  El comportamiento de los diagnósticos que se describe a continuación conserva
  la restauración temporal y la opción `--aun-con-orca`.

- Qué reacciona a cada clave. `toolkit-accessibility` (`org.gnome.desktop.interface`): `at-spi-bus-launcher` 2.56 la copia a `IsEnabled` (medido en la VM: pasa de falso a verdadero en menos de 1,5 s); Chromium y Firefox la leen al iniciar según su código (referencias 07 y 09); con at-spi 2.62 el lanzador ya no la lee (medido: `IsEnabled` no se mueve). `screen-reader-enabled` (`org.gnome.desktop.a11y.applications`): con 2.56 el lanzador pone `ScreenReaderEnabled` y también `IsEnabled` en verdadero (medido; con 2.62 no hace nada, medido); `gsd-a11y-settings` enciende `toolkit-accessibility` cuando cualquiera de las dos claves, la pantalla táctil o la lupa se activa (leído de las cadenas del binario, no ejecutado: la sesión descartable no corre gnome-settings-daemon); y `orca-autostart.desktop` lo usa como `AutostartCondition` con `X-GNOME-AutoRestart=true`, de modo que gnome-session arranca orca y lo vuelve a arrancar si muere (leído del archivo, gnome-session no está en la VM). Chromium y Firefox no leen esta clave.
- Se eligió: las dos escrituras son opciones apagadas por omisión (`diagnostico eventos --activar-toolkit`, `diagnostico ajustes --toolkit --lector`) y solo suben una clave a verdadero. `toolkit-accessibility` se escribe cuando se pide. `screen-reader-enabled` se escribe solo cuando se pide y orca no tiene autoarranque activo (la entrada del usuario con `Hidden=true` tapa a la del sistema); con `--aun-con-orca` se escribe igual. El lector definitivo deberá pedirla solo cuando blindtext sea el lector configurado de la sesión.
- Restauración: al terminar normalmente se devuelve cada clave a su valor anterior, en orden inverso (primero el lector, después `toolkit-accessibility`, porque `gsd-a11y-settings` puede apagar esa al ver que ningún lector queda anunciado). Una clave que otro proceso cambió mientras tanto no se pisa. `--conservar` y `--conservar-ajustes` dejan lo escrito. Si una escritura falla se deshace lo ya escrito.
- Por qué: escribir `screen-reader-enabled` no pide a los toolkits ni a los navegadores nada que no pida `toolkit-accessibility`, y a cambio hace que GNOME arranque orca, que reclama `org.gnome.Orca.KeyboardMonitor` (d07) y se pisaría con blindtext.
- Se descarta: ocultar el autoarranque de orca escribiendo `~/.config/autostart/orca-autostart.desktop` con `Hidden=true`, porque es una configuración persistente del usuario fuera de lo que se pidió. Queda como paso que el usuario puede hacer a mano.
- Qué se pierde: con orca instalado y autoarranque activo (el caso normal en Debian y GNOME) `screen-reader-enabled` no se escribe sin `--aun-con-orca`, así que en at-spi 2.56 los clientes que miran solo `ScreenReaderEnabled` (Qt) no ven un lector anunciado. Una señal que corte el comando antes del final no restaura nada. Al restaurar se escribe `false` explícito: `gsettings` no distingue una clave sin valor de una con el valor por omisión, y la clave queda en la base del usuario. Restaurar `toolkit-accessibility` a falso al salir deja sin accesibilidad a las aplicaciones que arranquen después (Chromium la lee una sola vez); para dejarla encendida está `--conservar-ajustes`. La interacción con `gsd-a11y-settings` no está probada.


## d29: estándar global

- Se adopta estandar-clean por pedido del usuario, en reemplazo de la skill de Rust. Adopción incremental y excepciones particulares en [decisión0029](decisiones/0029-estandar-global.md).

- [0030: alternativas InputCapture y libei](decisiones/0030-alternativas-entrada-eis.md): evaluación de f08.042/.043, sin activar portales ni sustituir monitor/captura.

- [0031: mapa XKB explícito](decisiones/0031-xkb-explicito.md): ABI propia, generaciones locales y límites de procedencia/seguimiento.

- [0032: primer PCM y Sonic](decisiones/0032-primer-pcm-y-sonic.md): frontera de medición, controles y evaluación de ruta acelerada sin afirmar calidad audible.

- [0033: aprendizaje con captura confirmada](decisiones/0033-aprendizaje-con-captura-confirmada.md).
- [0034: señales confinadas al hilo](decisiones/0034-senales-confinadas-al-hilo.md).
- [0035: medición comparada de reinyección](decisiones/0035-medicion-comparada-de-reinyeccion.md).
