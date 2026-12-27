# Esqueleto andante (f11.028): del foco al primer audio escrito

Fecha: 2026-11-16. Comando `blindtext diagnostico hablar-foco`, rama de trabajo del agente de Claude. Los datos crudos están en `docs/mediciones/2026-11-16-esqueleto-andante/`.

## Qué es

La primera ruta de punta a punta que habla. Un solo hilo (`hablar_foco/lazo.rs`) alterna eventos del bus de accesibilidad con trozos de síntesis:

- Eventos: `ServicioReconectable` y `TandaEventos`, igual que `diagnostico foco`. Cada cambio de foco nuevo (`object:state-changed:focused` con `dato1=1`) corta lo que se dice, toma nombre y rol del espejo y arma la frase «nombre, rol» (`mensajes::hablar_foco::escribir_frase_foco`). Si en una tanda llegan varios cambios de foco, se dice solo el último y los demás se cuentan como reemplazados.
- Voz y audio: espeak (`PreparacionEspeak`, `Espeak::crear`, `iniciar`, `sintetizar`) y el anillo de `infraestructura_audio` (`crear_flujo_audio`, `ControlAudio::cortar`, `preparar_generacion`, `escribir`) hacia un flujo de PipeWire. El orden de montaje es el de `primer_pcm.rs`, con las señales bloqueadas antes de crear hilos. No hizo falta mover nada a `infraestructura_audio`: `ProcesadorAudio` ya implementa `ProcesarAudio`.
- Marcas (f01.026 y f01.027): `concurrencia::crear_marcas`, cuatro etapas y el número de cambio de foco como causa. Etapas: evento recibido (el lazo sacó el evento del canal), foco resuelto (frase armada), orden a voz (`iniciar` devolvió) y primer PCM escrito (el anillo de audio aceptó muestras).
- Sin `Mutex`, sin registros y sin reservas por evento en el camino de un foco que el espejo ya conoce. Los búferes se reservan al empezar. Lo único que reserva es la consulta lenta al bus (`lote_foco`), cuando el espejo no conoce al objeto o su nombre está pendiente.

## Cómo se midió

- VM 201 (Debian 13, GNOME 48.7 headless en Wayland, at-spi 2.62 del prefijo `~/.local/opt/blindtext`, PipeWire privado 1.6.11 sin session manager y sumidero nulo, eSpeak NG 1.52). Perfil `release` oficial (lto fat), compilado en la VM.
- Guion: `scripts/pruebas-hablar-foco.sh --eventos 60 --binario target/release/blindtext --prefijo-atspi ~/.local/opt/blindtext`. Levanta el bus de sesión y PipeWire (`audio-nulo.sh`), gnome-shell headless, un teclado virtual de mutter (`teclado-virtual-gnome.py`, necesario porque sin teclado ninguna ventana recibe el foco), el comando, el enlace del flujo al sumidero (`enlazar-flujo-nulo.py`, reutiliza `medir-primer-pcm.py`) y la aplicación GTK4 de `prueba-aplicacion-gtk.py`, que mueve el foco entre una entrada y dos botones cada medio segundo. Un `Alt+Tab` enviado por el teclado virtual activa la ventana.
- Tres series de 60 a 62 cambios de foco cada una. Resumen de cada serie con `cargo run -p banco_latencia --example resumir_marcas < serie-N.txt`, que usa `banco_latencia::etapas::resumir` con el esquema de las cuatro etapas. Además hubo una corrida de depuración de 10 eventos, solo para comprobar el recorrido.

## Que habló de verdad

- El comando dijo en cada serie las frases «Aceptar, botón», «Cancelar, botón», «texto» (la entrada, sin nombre) y, una vez, «Main stage, ventana» (gnome-shell). Cada frase quedó en las líneas `dicho:` junto con su causa.
- El contador de muestras que el callback de PipeWire copió del anillo de audio (`audio_copiadas`) dio 621.718, 589.945 y 655.493 muestras en las tres series (de 22.050 Hz, unos 27 a 30 segundos de audio, que son frases cortadas por la siguiente). El flujo estuvo enlazado al sumidero nulo.
- No se oyó: el sumidero es nulo y esta máquina no tiene salida de audio. Nadie escuchó las frases ni se grabó el sumidero. Lo comprobado es que las muestras salieron del anillo hacia el callback con el flujo enlazado; no su contenido.

## Cifras (release, VM, tres series juntas: 181 causas completas y 3 incompletas)

Percentiles por rango más cercano, en microsegundos, calculados con la misma regla que `banco_latencia` sobre las 181 causas completas de las tres series. Pérdidas de marcas: cero en las tres series.

- Evento recibido a foco resuelto: p50 15,0; p95 27,5; p99 61,4; máximo 63,3.
- Foco resuelto a orden a voz: p50 1,7; p95 11,5; p99 22,7; máximo 26,9.
- Orden a voz a primer PCM escrito: p50 4.971; p95 20.072; p99 20.971; máximo 21.186.
- Punta a punta (evento recibido a primer PCM escrito): p50 4.996; p95 20.089; p99 20.989; máximo 21.201.
- Por serie, `resumir_marcas` dio punta a punta p50 6.176, 4.365 y 4.343, y p95 18.231, 20.694 y 19.858.

Las tres causas incompletas son cambios de foco cuya frase fue cortada por el cambio siguiente antes del primer PCM. Dos de ellas (objeto «panel» de gnome-shell, con el nombre pendiente) hicieron el lote de foco: el tramo evento a foco resuelto tardó 4,98 y 5,14 ms, que es lo que cuesta resolver un objeto desconocido con un viaje al bus. Esas causas no entran en los percentiles de arriba. El camino con el espejo caliente (el resto) queda en decenas de microsegundos.

## Lo que muestran los datos

- El tramo propio del lector (evento a orden de voz) es pequeño: menos de 30 µs en p95 con el espejo caliente.
- Casi toda la latencia está entre la orden y el primer PCM, y es bimodal según la frase anterior. Cuando se corta una frase que ya había terminado de sintetizarse (la entrada «texto», corta), la frase siguiente («Aceptar, botón») escribe su primer PCM en unos 0,31 ms mediana en las tres series (mínimo 0,28 ms). Con «Cancelar, botón» y «texto», que siguen a frases largas que quizá seguían sintetizándose, la mediana es de 9 a 12 ms y el máximo de 20 a 21 ms.
- Hipótesis, no verificada: cuando el cambio de foco corta una frase que espeak todavía sintetiza o tiene PCM esperando lugar, el trabajador de espeak tarda varios milisegundos en dejar la orden vieja y empezar la nueva. El código tiene una espera de 5 ms en el productor de voz (`ESPERA` en `infraestructura_voz/src/espeak.rs`, ya registrada en `docs/plan/latencia.md`) y no se midió cuánto tarda la síntesis en C en abandonar una orden cortada. Atribuirlo es el trabajo de f10.018 a f10.020. Con esta medición solo se puede decir que la mediana de 42 ms de `primer_pcm` (frase larga, sin corte, medida en el callback) no es la que se obtiene aquí, y que el piso de esta ruta es de unos 0,3 ms.

## Lo que no se midió

- La latencia desde la tecla o desde que la aplicación emite el evento (E0 y E1): `evento recibido` es el momento en que el lazo saca el evento del canal, no el de su llegada al socket. Tampoco entra el despertar del hilo.
- El primer PCM que se oye: la marca es la escritura en el anillo de audio, no el callback ni el dispositivo (E6 y E7). No hay marca en el callback.
- El perfil de producción de una aplicación real: la aplicación es una GTK4 de juguete con tres widgets, y la VM tiene 4 vCPU compartidas. Los números de la VM no son definitivos (riesgo r08).
- Las reservas de memoria del camino de un foco: no se midió con el asignador contador. Hay medición de las piezas sueltas (espejo, decodificador), no de la ruta completa. Lo único que se sabe es que el lazo no llama a `Vec`, `String` ni `format!` en el camino de un foco conocido.
- Otros toolkits (Qt, Firefox, Chromium) y foco real de teclado de un usuario: el foco salió de `grab_focus` de la aplicación de prueba con un teclado virtual.
- Hablar con frases largas o con el corte en medio de una oración: las frases son de dos o tres palabras.

## Reproducción

1. `scripts/vm.sh sincronizar`, y en la VM `cargo build --release -p arranque`.
2. `scripts/pruebas-hablar-foco.sh --eventos 60 --binario target/release/blindtext --salida SALIDA.txt --prefijo-atspi ~/.local/opt/blindtext`.
3. `cargo run -p banco_latencia --example resumir_marcas < SALIDA.txt`.

El guion falla alguna vez al abrir el teclado virtual de mutter (CreateSession venció en un intento de ocho). El script reintenta tres veces; si aun así falla, se repite.
