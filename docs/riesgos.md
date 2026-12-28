# riesgos

ordenados de mayor a menor impacto.

## r01: gnome o kde cierran el nombre de orca

- qué pasa: el acceso a `KeyboardMonitor` depende del nombre `org.gnome.Orca.KeyboardMonitor`.
- impacto: sin teclado no hay lector.
- medida: respaldo `evdev`, y propuesta upstream de nombre general.

## r02: chromium cambia la detección

- qué pasa: `IsOrcaProcess` busca el argumento `orca`.
- impacto: páginas y vscode con árbol incompleto.
- medida: `--force-renderer-accessibility` por aplicación, y propuesta upstream.

## r03: at-spi no se puede acelerar del lado del lector

- qué pasa: una aplicación con su hilo principal ocupado tarda en responder y en emitir eventos. el lector no puede cambiar eso.
- impacto: techo de latencia en gtk y qt.
- medida: espejo local, propiedades en eventos y plazos. newton a futuro.

## r04: voces neuronales a velocidad alta

- qué pasa: comprimir la duración degrada el habla, y un usuario experto escucha muy rápido.
- impacto: la voz linda no sirve para trabajar.
- medida: tres niveles de velocidad y cambio automático a espeak-ng.

## r05: primer audio neuronal más lento que lo esperado

- qué pasa: vits necesita correr el codificador antes del primer trozo.
- impacto: pierde contra espeak-ng en navegación rápida.
- medida: caché de frases, paquete prerenderizado y síntesis especulativa, más voz rápida para flechas y neuronal para lectura larga.

## r06: la gpu o npu no ayudan

- qué pasa: despertar el acelerador cuesta más que la inferencia corta.
- impacto: el trabajo de aceleración rinde poco en frases cortas.
- medida: selección por medición. sirve para lectura larga y voces más pesadas.

## r07: npu con formas fijas

- qué pasa: las npu prefieren formas fijas y las voces tienen largo variable.
- impacto: hay que compilar por recipientes y rellenar.
- medida: recipientes de largo y modelo partido en trozos fijos.

## r08: no hay equipo linux propio con audio

- qué pasa: el usuario trabaja en mac y el servidor de pruebas no tiene salida de audio cómoda.
- impacto: no se puede evaluar lo que importa: escuchar.
- medida: máquina virtual en la mac con audio virtual y, más adelante, equipo físico x86_64. la máquina virtual suma latencia propia, así que sus números de latencia no cuentan como definitivos.

## r09: ruptura de versiones de at-spi

- qué pasa: distribuciones con at-spi viejo no prenden `IsEnabled` solas.
- medida: el lector detecta la versión y escribe la propiedad.

## r10: seguridad de la captura de teclado

- qué pasa: el proceso que lee `evdev` ve contraseñas.
- medida: en GNOME, KDE, COSMIC y niri el lector no lee `evdev`. en Sway, Hyprland y X11 lo hace un hilo del
  lector, solo si el usuario instaló la regla y entró en su grupo ([decisión 0120](decisiones/0120-own-keyboard-monitor.md)).
  sin registros, suelta los teclados en otra sesión o en una consola, y el eco nunca dice una contraseña.
- pendiente: ese hilo está en el mismo proceso que lee páginas y corre los modelos de voz. `keyboard_capture`
  prueba el canal con un proceso aparte y todavía no captura nada.

## r11: mantenimiento de voces

- qué pasa: piper busca mantenedores y supertonic está archivado.
- medida: los modelos son archivos onnx que siguen funcionando. el código propio no depende de esos proyectos en ejecución.

## r12: licencias de voces

- qué pasa: cada voz tiene licencia propia. `es_AR-daniela` viene de un dataset cc by-sa 4.0.
- medida: registro de licencia por voz antes de distribuir. daniela no se publica: parte de una voz lessac, solo para investigación. mateo es unlicense.

## r13: tamaño del trabajo

- qué pasa: orca tiene unas 125.000 líneas de python. la lógica web sola son unas 6.900. `speech_generator.py` tiene 4.400.
- impacto: la paridad total lleva mucho tiempo.
- medida: hitos usables desde temprano y uso diario por el propio usuario.

## r14: coordenadas en wayland

- qué pasa: no hay coordenadas absolutas.
- impacto: revisión con mouse y revisión plana trabajan por ventana.
- medida: coordenadas de ventana, `PointerLocator` y pruebas por compositor.

## r15: aplicaciones en sandbox

- qué pasa: el proxy de flatpak agrega saltos.
- medida: pruebas aparte, sin asumir conexión directa.

## r16: cambios en la salida de audio

- qué pasa: auriculares, bluetooth o cambio de dispositivo.
- medida: seguir el dispositivo por defecto, avisar con voz y reconectar sin perder cola.

## r17: reinicio del bus de accesibilidad

- qué pasa: si muere el bus de accesibilidad (`at-spi-bus-launcher` y su `dbus-daemon`), GNOME no lo reinicia solo; el bus de sesión lo reactiva en el próximo `GetAddress`. El lector se reconecta (f04.024), pero gnome-shell y las aplicaciones ya abiertas siguen atadas al bus viejo y no aparecen en el nuevo. Medido en la VM el 2026-11-05: después de reconectar, `GetChildren` del escritorio dio cero aplicaciones.
- medida: avisar con voz que se perdió el bus y que hay que reiniciar las aplicaciones o la sesión (f11). Investigar si existe una forma de pedirles a los toolkits que se vuelvan a registrar; si no existe, es un aporte posible a at-spi (f36).

## r18: éxito silencioso de eSpeak con datos incompletos

- Qué pasa: en una copia privada sin es_dict, eSpeak del paquete 1.52.0+dfsg-5 informó preparación y síntesis exitosas, pero entregó 3461 muestras con energía cero. El control completo entregó 85145 muestras con energía positiva. Los tres procesos aislados terminaron normalmente; no se reprodujo un doble free.
- Impacto: un retorno C exitoso y un catálogo de voces presente no bastan para asegurar PCM con señal en una instalación incompleta. La guardia de la decisión0041 detecta ese caso durante la preparación; la decisión0042 comprueba también la recarga durante recuperación.
- Evidencia: sonda, inventarios y comprobador. Los 513 archivos originales quedaron intactos; solo se alteraron copias propias.
- Mitigación inicial: guardia operacional con error tipado y muestra descartada, fixtures por fase y nueva frontera de motor calentado; [contrato](decisiones/0041-salud-pcm-preparacion.md). La recuperación también valida señal antes de reanudar, conservando volumen cero; no hay supervisión continua de cambios externos ni garantía ante corrupción C arbitraria. Una señal no nula no acredita inteligibilidad ni audio físico. El plan histórico describe el análisis previo.
