# latencia: presupuesto, ruta crítica y compuertas

Escrito el 2026-11-15 por Claude, a pedido del usuario: revisar el proyecto y mejorar el plan para el máximo rendimiento y la mínima latencia. Este documento manda sobre el orden de trabajo: dice qué se hace primero, cuánto puede tardar cada etapa y qué medición hace falta para dar algo por bueno.

## diagnóstico al 2026-11-15

Datos del repositorio en `main` 1.01.96, sin interpretación:

- 231 de 1811 puntos acreditados, 12,76 %, en 15 días y 96 integraciones.
- f01, línea base de medición: 0 de 25 puntos. El crate `banco_latencia` tiene 5 líneas. No existe ninguna medición de Orca ni de punta a punta.
- f11, primer lector usable: 0 de 27 puntos. `aplicacion` tiene 873 líneas y `presentacion` 3. Ningún binario lee el escritorio en voz alta.
- `mensajes` tiene 14.520 líneas. Las últimas diez integraciones son de f15.005: unidades, decimales e importes.
- Única medición del camino de voz: de la orden al primer PCM con espeak-ng, 42 ms de mediana (`docs/mediciones/2026-11-13-primer-pcm/`). El objetivo completo de foco a primer audio es 30 ms. La causa de esos 42 ms no está atribuida.
- El lote de foco tiene un plazo fijo de 250 ms (`infraestructura_atspi/src/servicio.rs`), ocho veces el objetivo de foco a primer audio.
- El productor de voz espera lugar en el anillo de audio sondeando cada 5 ms (`infraestructura_voz/src/espeak.rs`, constante `ESPERA`).

Conclusión: la base (cable D-Bus, lazo, espejo, callback de audio) es sólida y está probada, pero el plan permitió profundizar en piezas sueltas sin unirlas ni medirlas. El orden original dejaba la medición continua para la fase f37, la última antes del retiro de Orca. Eso se corrige acá.

## reglas nuevas del plan

1. **Primero una ruta de punta a punta.** Antes de sumar funciones a cualquier pieza, tiene que existir una ruta mínima que hable: foco de una aplicación GTK4, nombre del objeto, espeak-ng, PipeWire. Es el punto f11.028. Lo que no esté en esa ruta espera.
2. **Nada se da por rápido sin marca de tiempo.** Cada etapa escribe marcas en un anillo (f01.026) y cada marca lleva el identificador de la causa (f01.027). Una afirmación de latencia sin serie guardada en `docs/mediciones/` no cuenta.
3. **La compuerta de latencia es parte de `verificar`.** Desde que exista el banco sintético (f01.030), `scripts/verificar.sh` falla si el percentil 95 o el 99 empeoran más que el margen medido (f01.031 y f01.032). Rige para todas las fases, no solo para f37.
4. **Ninguna fase cierra con su presupuesto roto.** El punto de cierre de cada fase incluye comparar sus etapas con el presupuesto de este documento. Si no cumple, la fase queda abierta o el presupuesto se cambia acá con el motivo y el número.
5. **Un punto que no acerca el hito vigente espera.** Mientras el hito 1 no esté marcado, solo se trabaja en la ruta crítica de abajo y en defectos. La paridad fina de texto (f15), preferencias y roles raros va después.
6. **Los números de la máquina virtual no son definitivos** (riesgo r08). Sirven para comparar antes y después en la misma máquina. Los objetivos se confirman en hardware físico (f01.033).

## presupuesto por etapa

The target workload is Down Arrow on a list with eSpeak NG and a warm
mirror. The Debian gate on `925baa7c` used a synthetic warm focus
provider and a PipeWire null sink. The values below use p95 unless
specified. Debian timing output.

- **E0, key to application event.** The toolkit owns this interval.
  `latency_benchmark` supplies the measurement. A complete result
  with and without the reader remains pending under f04.031.
- **E1, readable socket to filtered event.** `infrastructure_dbus`
  owns socket reception, with filtering in `infrastructure_atspi`.
  The budget is 0.2 ms. The current gate measured 0.132 ms from its
  event-received mark to filtering. From the readable socket to the
  published event, f02.038 measured at most 0.136 ms at p99 on
  recorded GTK4, Firefox and Chromium events.
  [Measurement](../mediciones/2026-12-14-socket-to-filtered/README.md).
- **E2, core wake.** `startup_layer` owns the core event loop. The
  wake target is 0.1 ms at p99. f11.029 measured 0.048 ms at p95 and
  0.077 ms at p99 with bus and core threads on the same CPU.
  [Core wake measurements](../mediciones/2026-11-17-despertar-100us.md).
- **E3, decision to resolved focus.** `startup_layer` coordinates the
  resolution with `infrastructure_atspi`. The warm, zero-request
  target is 0.3 ms. The gate measured 0.017 ms on that stage. f06.033
  covers deferred presentation when a provider request is needed.
- **E4, fast text normalization.** `messages` owns normalization.
  The budget is 0.2 ms. The highest median p95 across the five E4
  gate workloads was 0.001513 ms. The gate covers f11.032.
- **E5, speech order to first PCM.** `infrastructure_speech` owns
  synthesis. The eSpeak NG target is 5 ms. The gate measured 0.289 ms.
  The separate cache target is 0.1 ms. f10.018 through f10.023 cover
  first PCM, caching, and the speech worker.
- **E6, written PCM to delivery.** `infrastructure_audio` owns the
  PipeWire callback. The target is one cycle, or 2.67 ms at 128 frames
  and 48 kHz. The current VM gate measured 20.10 ms. f09.037 also
  measured the effective quantum and tested delivery under load.
  [Quantum and callback measurements](../mediciones/2026-11-19-node-latency.md).
- **E7, delivery through the audio device.** The physical device owns
  this interval and `infrastructure_audio` provides stream timing
  telemetry. The null-sink monitor interval was 4.40 ms. Device
  measurements remain pending under f01.034 and f09.037.

The design budget for E1 through E6 is 10 ms. The VM measured 24.68 ms
at p95 from the reader's event-received mark to the audible monitor
frame. The architecture's 30 ms end-to-end target also includes the
application event in E0.

Escenario de corte: de la tecla recibida en `hilo_entrada` a la generación subida, 50 µs en percentil 99 (f08.049); después un ciclo de audio más el fundido. El corte no pasa por el `hilo_nucleo` (f08.050).

Escenario de arranque: del `exec` a la primera palabra, 500 ms, con marca por etapa (f35.026).

## ruta crítica hasta el hito 1

En este orden. Cada paso deja un número guardado.

1. f11.028: esqueleto andante. Una ruta de foco a audio compuesta en `arranque`, aunque diga solo el nombre.
2. f01.026, f01.027 y f01.028: marcas por etapa con identificador de causa y `blindtext diagnostico latencia`.
3. f10.018 a f10.020: atribuir y bajar los 42 ms de primer PCM.
4. f01.030, f01.031 y f01.032: banco sintético sin escritorio y compuerta en `verificar`.
5. f01.037 con f01.016: Orca medido en los tres escenarios del hito 1 (corte, eco y flecha en lista).
6. f06.033 y f06.035: presentación en dos tiempos y precalentado al activar la ventana.
7. f08.049, f08.050 y f09.039: corte medido, independiente del núcleo, y corte más voz nueva en un mismo ciclo.
8. f11.030, f11.031 y f11.034: el último foco gana, decisión sin reservas y descarte ordenado bajo sobrecarga.
9. Resto de f11 y la compuerta f11.033: el hito 1 no se marca si no le gana a Orca en los tres escenarios.

## qué pasa con f37

f37 sigue siendo la fase de exprimir con perfilado, PGO y BOLT. Lo que cambia: sus mediciones (f37.001 a f37.005) se pueden y se deben correr desde que exista el esqueleto andante, y la compuerta f37.019 queda adelantada por f01.031. f37 ya no es el primer momento en que se mira el rendimiento.

## cómo se mantiene este documento

- Cada medición nueva reemplaza el objetivo de diseño por el número medido, con enlace a la serie.
- Si una etapa no puede cumplir, se cambia el presupuesto acá, con motivo, y se ajusta `docs/arquitectura.md`.
- El reparto de etapas entre Claude y Codex está en `docs/coordinacion/tablero.md`.
