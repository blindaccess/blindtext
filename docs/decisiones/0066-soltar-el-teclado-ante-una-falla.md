# 0066: el teclado no queda capturado si el lector muere

## contexto

f08.025: si el lector muere de golpe mientras tiene capturadas las teclas del lector, el teclado no
puede quedar inutilizable. Hay que saber qué pasa en cada forma de morir y arreglar lo que falte.

El monitor de teclado reclama `org.gnome.Orca.KeyboardMonitor` en el bus de sesión y registra sus
capturas con `SetKeyGrabs` en el administrador de accesibilidad de GNOME; las capturas viven en la
sesión del compositor y se sueltan cuando esa conexión se cierra o cuando se pide vaciarlas.

## qué pasa hoy, caso por caso

- **Pánico en el hilo de entrada**: el servicio de entrada atrapa el pánico (`catch_unwind`), lo
  devuelve como `panico` en el cierre y el monitor se cierra en el hilo de control. Las capturas se
  sueltan.
- **Pánico en el lazo**: el desenrollado de `correr` destruye el `HiloEntrada` que vive en esa
  función; su `Drop` pide la parada, une el hilo y cierra el monitor (y con él la conexión, que
  suelta las capturas). Medido en la VM con un pánico provocado en el lazo a los 9 s de arrancar:
  después del pánico, las teclas que mandó el conductor siguieron llegando a la aplicación de
  prueba (sus pasos de `cursor N` aparecen después de la hora del pánico). Es la prueba real que
  pedía el punto.
- **Error que hace salir a `main`**: `correr` une la entrada y cierra el monitor en el camino normal
  antes de devolver el error; las capturas se sueltan.
- **SIGTERM**: el lazo ve la señal, sale por el camino normal y cierra igual que el caso anterior.
- **SIGKILL**: no hay desenrollado posible; lo que suelta las capturas es el cierre de la conexión
  al morir el proceso. Ya medido en f11.020 (2026-11-19) y en el reinicio del servicio: después de
  matarlo, el teclado vuelve.
- **Hilo trabado que no muere**: el cierre espera el `join` sin plazo duro (`HiloEntrada::esperar`
  y `MonitorTeclado::cerrar` lo dicen), así que un hilo que nunca vuelve deja las capturas puestas
  mientras el proceso siga vivo. Es el único caso sin red: no se arregló hoy.

## decisión

- No se agregó un gancho de pánico propio: el desenrollado ya destruye el `HiloEntrada` y el
  monitor, y con él la conexión que suelta las capturas. Un gancho aparte duplicaría ese cierre y
  correría en medio de un pánico, donde no conviene pedir nada al bus.
- Queda como deuda el hilo trabado: la salida correcta es un plazo en el cierre del monitor que, al
  vencer, cierre la conexión del bus sin esperar al hilo (las capturas viven en la sesión, no en el
  hilo), y contarlo. Necesita su propia medición y su prueba con un hilo que no vuelve.

## pruebas y límites

- La prueba real del pánico se hizo con una opción de diagnóstico (`BLINDTEXT_PANICO_MS`) que
  mataba el lazo a los N milisegundos; se quitó después de medir porque sumaba un campo, una línea y
  un método público al lazo, y los tres topes congelados la rechazaron. Los números del párrafo del
  lazo salen de esa corrida: pánico en el lazo a los 9 s, pasos de la aplicación después.
- No se probó en vivo el pánico del hilo de entrada ni el de audio: el primero está cubierto por
  `catch_unwind` y su cierre en control (pruebas del servicio de entrada); el segundo, que corre en
  la hebra de PipeWire, termina el proceso por ser FFI y cae en el caso de SIGKILL.
- No se probó el hilo trabado: no hay todavía un plazo que lo corte.
