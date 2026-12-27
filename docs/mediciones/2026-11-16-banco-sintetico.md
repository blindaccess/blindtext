# Banco sintético de latencia y compuerta (f01.028, f01.030, f01.031, f01.032)

Fecha: 2026-11-16. Rama de trabajo del agente de Claude, base main 1.02.01. Datos crudos en `docs/mediciones/2026-11-16-banco-sintetico/` (diez corridas: la salida de `hablar-foco` y su resumen con `diagnostico latencia --json`). Línea base en `docs/mediciones/linea-base.toml`. Decisión de capas en `docs/decisiones/0052-calculo-de-latencia-en-concurrencia.md`.

## Qué hay

- `blindtext diagnostico latencia [ARCHIVO] [--json]` (f01.028): percentiles 50, 95, 99 y máximo por tramo entre etapas y de punta a punta, una línea por tramo, a partir de las marcas crudas que imprime `hablar-foco` (archivo o entrada estándar, en texto o en json). Las duraciones van en nanosegundos. Falla si no hay marcas o si ninguna causa llegó a todas las etapas.
- `scripts/banco-sintetico.sh` y `scripts/banco-aplicacion-falsa.py` (f01.030): una corrida de `hablar-foco` sin escritorio, sin gtk y sin compositor. El guion levanta PipeWire privado con sumidero nulo (`scripts/audio-nulo.sh`) y un `dbus-daemon` privado como bus de accesibilidad (`AT_SPI_BUS_ADDRESS`, sin bus de sesión). La aplicación falsa (python con Gio, el mismo `python3-gi` que usan las demás pruebas) toma `org.a11y.atspi.Registry`, lista una aplicación con un marco y botones, contesta `Cache.GetItems`, `Accessible` y `Application` por el bus, y cuando `hablar-foco` está listo y su flujo enlazado al sumidero empieza a emitir `object:state-changed:focused` con pausa más jitter de semilla fija. Cada emisión deja la hora de `CLOCK_MONOTONIC` en `ARCHIVO.emitidos`. Con `ATSPI_DISABLE_P2P=1`, todo pasa por el bus.
- `scripts/banco-latencia.sh` y `scripts/compuerta_latencia.py` (f01.031 y f01.032): repite el banco, resume cada corrida, compara con la línea base o calcula la dispersión.
- Compuerta en `scripts/verificar.sh`, paso `latencia` (solo linux; en otros sistemas se saltea con un aviso y el total sigue en 9). Con el paso, el verificar de linux pasa de siete a ocho compuertas: `scripts/evidencia_linux.py` y su prueba exigen ahora las ocho.

## Cómo se corre

- Una corrida: `scripts/banco-sintetico.sh --salida corrida.txt [--binario target/debug/blindtext] [--eventos 60] [--escenario caliente|frio] [--semilla 1]`; después `blindtext diagnostico latencia corrida.txt`.
- La compuerta a mano: `scripts/banco-latencia.sh` (tres corridas, mediana, compara con `docs/mediciones/linea-base.toml`).
- Dispersión: `scripts/banco-latencia.sh --corridas 10 --dispersion --directorio DIR`.
- Línea base nueva: `scripts/banco-latencia.sh --corridas 10 --escribir-linea docs/mediciones/linea-base.toml --margen-relativo 0.3 --margen-absoluto-ns 250000 --causas-minimas 54`.
- Requisitos: linux, `dbus-daemon`, `python3` con `gi`, el prefijo de PipeWire privado (`~/.local/opt/blindtext-pipewire-1.6.11`, o `BLINDTEXT_PIPEWIRE_PREFIX`) y el binario compilado. Si falta algo, el paso de `verificar.sh` queda salteado (código 2), no aprobado.

## Dónde se mide

VM 201 (Debian 13, kernel 7.2.12 cloud, 4 vCPU compartidas, CPU del anfitrión i5-1240P), perfil `dev` del binario (`cargo build -p arranque`, sin optimizar), PipeWire 1.6.11 privado con sumidero nulo, eSpeak NG 1.52, `dbus-daemon` 1.16.2. Cada corrida son 60 cambios de foco, uno cada 400 a 700 ms con semilla fija, sobre tres botones que el caché ya trajo (escenario `caliente`: el espejo los conoce, cero viajes por foco). Sin otra carga en la VM. Las cifras sirven para comparar antes y después en la misma máquina (riesgo r08); no son las del hardware real (f01.033).

Lo que el banco no mide: de la tecla a que la aplicación emite (E0) y del bus al lazo (E1). La hora de `evento_recibido` es la del lazo de `hablar-foco` (su propio `Instant`), no se puede restar de la de emisión de otro proceso sin un reloj común; `ARCHIVO.emitidos` guarda la emisión para cuando ese reloj exista, y hoy solo se usa para comprobar que cada emisión produjo su frase (`dicho`). El perfil `dev` agranda lo que es cómputo de Rust y no cambia el ciclo de audio, que domina dos de las seis etapas.

## Cifras: la línea base (mediana de diez corridas, perfil dev, 60 eventos)

Cada corrida entra por `diagnostico latencia --json`; la línea es la mediana de cada percentil entre las diez corridas (semillas 1 a 10).

- evento recibido a foco resuelto: p50 63 µs, p95 82 µs, p99 95 µs.
- foco resuelto a orden de voz: p50 7 µs, p95 10 µs, p99 16 µs.
- orden de voz a primer PCM escrito: p50 181 µs, p95 258 µs, p99 314 µs.
- primer PCM escrito a primer cuadro entregado (espera al próximo ciclo del grafo, 21,3 ms): p50 10,14 ms, p95 20,73 ms, p99 21,24 ms.
- primer cuadro entregado a primer cuadro audible (los ceros del principio que deja el recorte): constante en 4,40 ms.
- punta a punta, de evento recibido a primer cuadro audible: p50 12,85 ms, p95 24,99 ms, p99 25,81 ms.

El punta a punta de esta tanda coincide con lo que midió `docs/mediciones/2026-11-16-recorte-silencio.md` con una aplicación gtk4 real (p50 de unos 14,6 ms, en release): el banco sintético reproduce el orden de magnitud sin escritorio. Con el escenario `frio` (el espejo no conoce el objeto, un lote de foco por evento) una corrida corta de cinco focos dio evento a foco resuelto de unos 1,5 ms, contra 0,06 ms en caliente: la diferencia es el viaje al bus.

## Dispersión entre corridas (f01.032)

Diez corridas, mismas condiciones, semillas 1 a 10. Mínimo, mediana y máximo por etapa; separación es (máximo menos mínimo) sobre la mediana.

- evento a foco resuelto: p95 de 0,08 a 0,09 ms (separación 15 %), p99 de 0,09 a 0,11 ms (27 %).
- foco resuelto a orden de voz: p95 0,01 ms (14 %), p99 de 0,01 a 0,03 ms (138 %, 16 µs de diferencia).
- orden de voz a primer PCM: p95 de 0,24 a 0,28 ms (17 %), p99 de 0,28 a 0,35 ms (22 %).
- primer PCM a primer cuadro entregado: p95 de 19,79 a 21,19 ms (7 %), p99 de 20,79 a 21,55 ms (4 %).
- primer cuadro entregado a audible: sin dispersión.
- punta a punta: p95 de 21,37 a 25,52 ms (17 %), p99 de 25,25 a 26,05 ms (3 %).

Con esos datos, mirando también las 120 maneras de elegir tres corridas entre las diez (la compuerta usa la mediana de tres): la peor mediana de tres sube como máximo 12 % o 24 µs sobre la línea en las etapas cortas (31 % en el p99 de foco a orden, que son 5 µs), y 2 % o 0,45 ms en las que esperan al ciclo de audio. Una sola corrida, la peor de las diez, sube 19 % o 36 µs en las etapas cortas (el doble, 16 µs, en la de 10 µs) y 2 % o 0,53 ms en las largas.

## Margen elegido

Una cifra falla si pasa de `línea * 1,30 + 0,25 ms`, para el p95 y para el p99 de cada etapa y del punta a punta (`margen_relativo = 0.3`, `margen_absoluto_ns = 250000`). Por qué:

- El margen relativo es unas 1,5 veces el peor 19 % de una corrida sola entre las diez y mucho más que el 2 % de las etapas largas.
- El margen absoluto cubre las etapas de decenas de microsegundos, donde un tropiezo del planificador pesa más que la etapa (el p99 de 10 µs llegó a 32 µs): 250 µs es unas diez veces la mayor desviación observada en ellas.
- Se usa la mediana de tres corridas y, si la comparación falla, `verificar.sh` repite una vez con otras semillas (11 a 13): el azar del medidor tendría que fallar dos veces seguidas, y una regresión real falla las dos.
- Cada corrida necesita al menos 54 causas completas de 60 y ninguna marca perdida; si no, no mide nada y falla.

Qué detecta: una etapa que sube más de unos 0,3 ms más 30 % (la espera al ciclo de audio, que sube a 27 ms de p95, o el punta a punta, que pasa de unos 32 ms), por ejemplo volver a un anillo de audio lleno tras el corte (decisión 0051, de más de 20 ms) o un viaje al bus donde debía haber cero. Qué no detecta: una regresión de 100 o 200 µs en una etapa corta (el sondeo de 250 µs que quitó la decisión 0050 queda por debajo). Esa fineza pide hardware real y varias máquinas (f01.033); el banco de la VM está para que no se cuelen las que valen milisegundos.

## Compuerta en `verificar.sh`

Paso `latencia`, después de `pruebas`: compila el binario (`cargo build -p arranque --bin blindtext`), corre tres corridas de 60 focos (unos dos minutos), compara con la línea base y, si falla, repite una vez. Código 2 (salteado) si falta una herramienta, python con `gi` o el PipeWire privado; código 1 si empeoró. Solo en linux; en la Mac `verificar.sh` lo saltea y lo dice como aviso, sin cambiar el total de nueve pasos ni su resultado. El JSON de `verificar.sh --json` conserva sus campos: en linux tiene ocho pasos (el nuevo se llama `latencia`).

## La compuerta detecta una regresión real

Para comprobar que no es decorativa se quitó el límite de adelanto del productor de audio (`--adelanto 0`, lo que arregló la decisión 0051) y se corrieron tres corridas con las semillas 1 a 3 contra la línea base. Fallan cuatro cifras, con código de salida 1: orden de voz a primer PCM, p95 de 20,28 ms contra 0,26 ms de la línea (tope 0,59 ms) y p99 de 21,27 ms; punta a punta, p95 de 41,66 ms contra 24,99 ms (tope 32,74 ms) y p99 de 42,61 ms contra 25,81 ms. Lo demás queda dentro del margen. Es el mismo defecto que midió la decisión 0051 (de evento a primer cuadro entregado, p99 de 21,6 a 42,3 ms).

## Verificación completa

`scripts/verificar.sh` en la VM, con el árbol de HEAD como repositorio para el trinquete del estándar: ocho de ocho pasos (formato, clippy, arquitectura, pruebas, latencia, audit, deny, duplicación), cero fallidas y cero salteadas, y la evidencia Linux emitida con las ocho compuertas (684 fuentes). En la Mac, `verificar.sh --json` mantiene sus nueve pasos y sus campos: ocho aprobados y las pruebas salteadas (no hay evidencia de Linux para ese árbol), más un aviso que dice que la compuerta de latencia solo corre en linux. Una primera pasada en la VM, con un repositorio sin commits, falló `arquitectura` y `duplicación` porque el detector pide `HEAD`; la compuerta de latencia pasó en las dos pasadas.

## Pendiente

- Hardware físico (f01.033) y el valor definitivo de los márgenes ahí.
- Una corrida de diez minutos bajo carga para ver si el margen aguanta ruido de otros procesos de la VM (los demás agentes compilan en la misma máquina: la repetición de la compuerta existe por eso).
- Un reloj común entre la aplicación falsa y `hablar-foco` para medir E0 y E1 (f04.031, f02.038).
- El escenario `frio` y los de ráfaga y escritura rápida (f01.035, f01.036) con su propia línea base.
