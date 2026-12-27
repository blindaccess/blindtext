# referencia 06: kernel linux

fuentes leídas de `torvalds/linux` rama master el 2026-11-01: `Documentation/admin-guide/spkguide.txt`, `Documentation/ABI/stable/sysfs-driver-speakup`, `drivers/accessibility/`, `Documentation/input/`, `include/uapi/linux/`, `drivers/tty/vt/vc_screen.c`, `Documentation/accel/`, `Documentation/scheduler/`, `Documentation/power/pm_qos_interface.rst`.

## qué es el núcleo de accesibilidad en linux

hay dos cosas que se pueden llamar así, y este proyecto usa las dos:

- at-spi2-core: el núcleo de accesibilidad del escritorio. está en las referencias 01 a 04.
- el soporte del kernel: `CONFIG_ACCESSIBILITY`, en `drivers/accessibility/`. sirve para la consola de texto, antes de que exista un escritorio.

la carpeta `Documentation/accessibility` ya no existe en el árbol: la documentación de speakup está en `Documentation/admin-guide/spkguide.txt` y en el abi.

## opciones del kernel

- `CONFIG_ACCESSIBILITY`: menú general.
- `CONFIG_A11Y_BRAILLE_CONSOLE`: consola en un dispositivo braille por puerto serie, con `console=brl,ttyS0`. hoy solo visiobraille.
- `CONFIG_SPEAKUP`: lector de pantalla dentro del kernel.
- `CONFIG_SPEAKUP_SYNTH_SOFT`: sintetizador por software en espacio de usuario. es la opción que le importa a blindtext.
- el resto son sintetizadores de hardware: `ACNTSA`, `ACNTPC`, `APOLLO`, `AUDPTR`, `BNS`, `DECTLK`, `DECEXT`, `DECPC`, `DTLK`, `KEYPC`, `LTLK`, `SPKOUT`, `TXPRT`, `DUMMY`.

## speakup como cliente de nuestra voz

speakup lee la consola y le manda texto a un sintetizador. si el sintetizador es `soft`, el texto sale por un dispositivo que lee un programa común.

- `/dev/softsynth`: solo latin-1, salta lo demás. dispositivo misc 10:26.
- `/dev/softsynthu`: la variante en utf-8 que define `speakup_soft.c`.
- operaciones: `read` entrega texto y comandos, `write` devuelve índices, `poll` avisa que hay datos.
- `espeakup` es el programa clásico que hace esto. blindtext puede hacer lo mismo y dar voz neuronal en la consola.
- se elige en el arranque con `speakup.synth=soft`.

### ajustes en `/sys/accessibility/speakup/`

generales: `attrib_bleep`, `bell_pos`, `bleeps`, `bleep_time`, `cursor_time`, `cur_phonetic`, `delimiters`, `ex_num`, `key_echo`, `keymap`, `no_interrupt`, `punc_all`, `punc_level`, `punc_most`, `punc_some`, `reading_punc`, `repeats`, `say_control`, `say_word_ctl`, `silent`, `spell_delay`, `synth`, `synth_direct`, `version`.

traducciones en `i18n/`: `announcements`, `chartab`, `ctl_keys`, `function_names`, `states`, `characters`, `colors`, `formatted`, `key_names`.

por sintetizador en `<nombre>/`: `caps_start`, `caps_stop`, `delay_time`, `direct`, `freq`, `flush_time`, `full_time`, `jiffy_delta`, `pitch`, `inflection`, `punct`, `rate`, `tone`, `trigger_time`, `voice`, `vol`.

## pantalla de la consola

- `/dev/vcs`: la consola visible ahora.
- `/dev/vcsN`: la consola n, un byte por celda.
- `/dev/vcsaN`: con atributos y un encabezado de 4 bytes: líneas, columnas, x, y. el par atributo y carácter usa el orden nativo.
- `/dev/vcsuN`: valores unicode de 4 bytes.
- `/dev/vcsuaN`: unicode con atributos, todavía sin implementar según `vc_screen.c`.

ioctl de `linux/vt.h`: `VT_OPENQRY`, `VT_GETMODE`, `VT_SETMODE`, `VT_GETSTATE`, `VT_SENDSIG`, `VT_RELDISP`, `VT_ACTIVATE`, `VT_WAITACTIVE`, `VT_DISALLOCATE`, `VT_RESIZE`, `VT_RESIZEX`, `VT_LOCKSWITCH`, `VT_UNLOCKSWITCH`, `VT_GETHIFONTMASK`, `VT_WAITEVENT`, `VT_SETACTIVATE`, `VT_GETCONSIZECSRPOS`.

eventos de `VT_WAITEVENT`: `VT_EVENT_SWITCH`, `VT_EVENT_BLANK`, `VT_EVENT_UNBLANK`, `VT_EVENT_RESIZE`.

subcomandos de `TIOCLINUX` en `linux/tiocl.h`: `TIOCL_SETSEL`, `TIOCL_PASTESEL`, `TIOCL_UNBLANKSCREEN`, `TIOCL_SELLOADLUT`, `TIOCL_GETSHIFTSTATE`, `TIOCL_GETMOUSEREPORTING`, `TIOCL_SETVESABLANK`, `TIOCL_SETKMSGREDIRECT`, `TIOCL_GETFGCONSOLE`, `TIOCL_SCROLLCONSOLE`, `TIOCL_BLANKSCREEN`, `TIOCL_BLANKEDSCREEN`, `TIOCL_GETKMSGREDIRECT`, `TIOCL_GETBRACKETEDPASTE`.

## teclado directo: evdev

cada teclado es un `/dev/input/eventN`. leerlo es la vía de menor latencia que existe, porque no pasa por el compositor ni por d-bus. también es la más delicada: quien lee eso puede registrar contraseñas.

- lectura: estructuras `input_event` por `read`.
- ioctl de `linux/input.h`: `EVIOCGVERSION`, `EVIOCGID`, `EVIOCGREP`, `EVIOCSREP`, `EVIOCGKEYCODE`, `EVIOCGKEYCODE_V2`, `EVIOCSKEYCODE`, `EVIOCSKEYCODE_V2`, `EVIOCGNAME`, `EVIOCGPHYS`, `EVIOCGUNIQ`, `EVIOCGPROP`, `EVIOCGMTSLOTS`, `EVIOCGKEY`, `EVIOCGLED`, `EVIOCGSND`, `EVIOCGSW`, `EVIOCGBIT`, `EVIOCGABS`, `EVIOCSABS`, `EVIOCSFF`, `EVIOCRMFF`, `EVIOCGEFFECTS`, `EVIOCGRAB`, `EVIOCREVOKE`, `EVIOCGMASK`, `EVIOCSMASK`, `EVIOCSCLOCKID`.
- `EVIOCGRAB` da exclusividad sobre el dispositivo: las teclas ya no llegan al compositor.
- `EVIOCSCLOCKID` permite elegir `CLOCK_MONOTONIC`, que es lo que se necesita para medir latencia.
- `EVIOCREVOKE` corta el acceso de un descriptor.
- los permisos normales piden el grupo `input` o una regla de udev.

### Sincronización de estado y límite del traspaso (2026-11-12)

`EVIOCGKEY(96)` entrega los 768 bits de estado, distintos de las capacidades de `EVIOCGBIT`. En Linux 6.12, `evdev_handle_get_val` también purga los eventos `EV_KEY` pendientes del cliente que consulta; pueden quedar sincronizaciones u otros tipos. La operación puede dormir y reservar memoria dentro del kernel. Se expone como sincronización de control, sin intercalarla en la reinyección activa. Un error deja el estado desconocido.

La instantánea no registra qué recibió otro consumidor ni hace atómica la transición con `EVIOCGRAB`. La sonda propia reproduce una presión observada antes de tomar otra captura y una liberación oculta durante ella: el estado global queda vacío mientras el observador conserva la presión. No alcanza para activar el respaldo físico ni para reparar el estado del compositor.

Fuentes: [evdev.c v6.12](https://github.com/torvalds/linux/blob/v6.12/drivers/input/evdev.c#L820), [input.h](https://github.com/torvalds/linux/blob/v6.12/include/uapi/linux/input.h). Evidencia de ejecución en `docs/revisiones/2026-11-12-estado-permisos/`.

## teclado sintético: uinput

si el lector captura el teclado con `EVIOCGRAB`, las teclas que no son suyas hay que reinyectarlas por un dispositivo virtual.

- dispositivo: `/dev/uinput` o `/dev/input/uinput`.
- ioctl de `linux/uinput.h`: `UI_DEV_CREATE`, `UI_DEV_DESTROY`, `UI_DEV_SETUP`, `UI_ABS_SETUP`, `UI_SET_EVBIT`, `UI_SET_KEYBIT`, `UI_SET_RELBIT`, `UI_SET_ABSBIT`, `UI_SET_MSCBIT`, `UI_SET_LEDBIT`, `UI_SET_SNDBIT`, `UI_SET_FFBIT`, `UI_SET_PHYS`, `UI_SET_SWBIT`, `UI_SET_PROPBIT`, `UI_BEGIN_FF_UPLOAD`, `UI_END_FF_UPLOAD`, `UI_BEGIN_FF_ERASE`, `UI_END_FF_ERASE`, `UI_GET_SYSNAME`, `UI_GET_VERSION`.
- después de `UI_DEV_CREATE` hay que dar tiempo a que los demás detecten el dispositivo.
- la documentación recomienda libevdev, pero son pocas llamadas y se hacen directo.
- odilia separa la captura en un proceso aparte, `odilia-input-server-keyboard`, con un fork del crate `rdev`, y habla con el lector por un socket unix. su motivo declarado es la seguridad.

## aceleradores: subsistema accel

- dispositivos: `/dev/accel/accel*`, número mayor 261.
- sysfs: `/sys/class/accel/accel*/`.
- debugfs: `/sys/kernel/debug/accel/*/`.
- intel npu: controlador `DRM_ACCEL_IVPU`, módulo `intel_vpu`, solo x86_64, desde meteor lake.
- amd npu: controlador `amdxdna`, documentado en `Documentation/accel/amdxdna/amdnpu.rst`.
- otros en el árbol: `qaic` y `rocket`.

## tiempo real y planificador

- `sched_setattr` permite pedir una porción de tiempo menor bajo eevdf. la documentación lo señala como la vía para tareas sensibles a latencia.
- `SCHED_FIFO` y `SCHED_RR`: tiempo real clásico. requieren permiso o rtkit.
- `SCHED_DEADLINE`: tiempo real por plazos, en `Documentation/scheduler/sched-deadline.rst`.
- `sched_ext`: planificadores cargables, en `Documentation/scheduler/sched-ext.rst`.
- `/dev/cpu_dma_latency`: pide al kernel que no entre en estados de sueño profundos mientras el archivo esté abierto.
- `/dev/cpu_wakeup_latency`: lo mismo para el sueño del sistema.
- `madvise` con `MADV_HUGEPAGE`: páginas grandes para los pesos del modelo, en `Documentation/admin-guide/mm/transhuge.rst`.
- `mlockall`: evita que la memoria del hilo de audio se vaya a disco.

## otras llamadas del sistema que usa el diseño

- `epoll`, `eventfd`, `timerfd`, `signalfd`: base del lazo de eventos sin runtime.
- `io_uring`: alternativa a evaluar por medición.
- `memfd_create`: buffers compartidos.
- `mmap`: carga de modelos y paquetes de audio.
- `prctl` con `PR_SET_NAME`: cambia `/proc/<pid>/comm`.
- `SCM_RIGHTS`: paso de descriptores por d-bus, que usa spiel.
