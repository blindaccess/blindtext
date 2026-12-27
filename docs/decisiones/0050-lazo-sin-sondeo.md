# 0050: el lazo del núcleo duerme en un solo punto y lo despiertan sus fuentes

Escala: f11.029, sobre el lazo de `diagnostico hablar-foco` (`crates/arranque/src/diagnostico/hablar_foco/lazo.rs`), que es el esqueleto del hilo del núcleo. Medición en `docs/mediciones/2026-11-16-lazo-sin-sondeo.md`.

Decisión: el lazo no sondea. Su único punto de espera es `thread::park_timeout` (dentro de `ServicioReconectable::esperar`), con un plazo igual al próximo vencimiento real: el intento de reconexión del bus, el cierre y, como tope, 100 ms para volver a mirar las señales de terminación, que no son urgentes. No hay espera corta por «hay voz en curso».

Quién despierta al lazo:

- El bus: el emisor de eventos hace `unpark` del hilo que creó el canal (el del lazo). Ya era así.
- La voz: `Espeak::registrar_consumidor(Thread)` guarda el hilo consumidor en un `OnceLock` compartido con el trabajador (se escribe una vez, después solo se lee, sin cerrojos). El trabajador hace `unpark` tras publicar un bloque de PCM o un fin, al terminar de procesar una orden (incluidas las saltadas por un corte) y al fallar la síntesis. Es solo un aviso: no cambia la contrapresión, los plazos ni los cortes del trabajador.
- El audio: `ProductorAudio` levanta una bandera atómica «esperando espacio» cuando el anillo está lleno, y reintenta una vez; si el reintento entra, la baja. El callback de PipeWire (`ProcesadorAudio::procesar_y_avisar`), tras consumir, hace `swap(false)` de la bandera y, solo si estaba levantada, `unpark` del hilo registrado con `con_despertar`, una sola vez. Sin bandera no hay `unpark`. El hilo se fija antes de entregar el procesador al backend: nadie lo cambia mientras corre el flujo, por lo que no hace falta `Mutex`. Las dos barreras `fence(SeqCst)` (una tras levantar la bandera, otra antes de leerla en el callback) evitan perder el aviso entre el último intento del productor y el consumo del callback.

Registro: el hilo que registra en voz y en audio es el que corre el lazo (`montaje::montar` corre en él), y es el mismo en el que nace el canal de eventos del bus. Registrar en voz es de una sola vez.

Lo que no cambia: la espera de 5 ms del trabajador de espeak (`ESPERA` en `infraestructura_voz/src/espeak.rs`) es un tope de tiempo y no un sondeo: el consumidor ya hace `unpark` del trabajador al retirar cada mensaje y el corte y la orden nueva también lo hacen. La medición mostró que no es la causa de la latencia bimodal del primer PCM al cortar: esa latencia es el anillo de audio lleno de bloques obsoletos hasta el próximo ciclo de PipeWire. Por eso no se tocó.

Cuidado con la deuda congelada: `espeak.rs` y `flujo.rs` están en la lista congelada de tamaño. Para no crecer, `FalloSintesis` y `ErrorFlujoAudio` pasaron a archivos propios y la lista se achicó con `lista.py achicar`.

Revertir: quitar los registros y los avisos de las tres fuentes y volver a una espera corta mientras haya voz en curso.
