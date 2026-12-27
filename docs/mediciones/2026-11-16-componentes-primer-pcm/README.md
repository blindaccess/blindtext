# Componentes del primer PCM: eSpeak y PipeWire

2026-11-16, rama codex sobre main1.01.97, commit de fuentes `fc9edff1219f52cb8f825ffc135660ab568e319c`. Rust1.100.0, Linux nativo en la VM compartida, PipeWire privado1.6.11 y paquete eSpeak NG Debian1.52.0+dfsg-5. Escala: instrumentación y experimento de módulo en copias aisladas; no se cambia todavía el lector productivo.

## Qué significa el extremo medido

El CSV histórico llama primer_pcm a la primera observación de una muestra float32 finita distinta de cero en el callback, tras ProcesadorAudio y antes de queue_buffer. No es la primera muestra copiada, el instante de presentación de la muestra dentro del bloque, ni audio físico. El prefijo y el desplazamiento dentro del callback se registran aparte, en cuadros mono de22050Hz, con duraciones racionales exactas. El grafo es48000Hz; sus cuadros no se equiparan a los del stream.

Las marcas usan un origen Instant común, IDs1..25 no reutilizados y bancos fijos de atómicos. Los callbacks no escriben archivos ni reservan para trazar; la exportación se hace en frío tras drenar. Se exige un esquema fijo de15eventos y todos sus extremos, sin inferir etapas esperadas de lo que sobrevivió. Los consumidores pueden adelantarse a las marcas posteriores al retorno de publicar o aceptar; se guardan brackets y un orden causal parcial para no inventar una serialización.

Los tiempos por tramo reconstruyen exactamente el delta de cada causa. Los percentiles de tramos distintos no se suman. La síntesis completa del worker incluye contrapresión de PCM y se solapa con reproducción; no equivale a CPU de eSpeak. El control C separado mide esa CPU sin PipeWire ni esperas en el callback.

## Protocolo y condiciones rechazadas

Misma frase histórica, es-419, velocidad175, tono50 y volumen100. Cada proceso prepara el backend y ejecuta25pedidos: uno inicial, cuatro de calentamiento y veinte calientes. Cada condición usa cuatro procesos nuevos en ABBA: base, instrumentado, instrumentado, base. Se conservan CSV, stderr, estado, preparación y grafos antes/enlazado/después. La comparación del recorte usa ambas variantes instrumentadas para controlar ese costo.

- `quantum-defecto`: servidor privado con configuración histórica; observa1024cuadros de grafo y470/471del stream.
- `quantum-128`: **pedido ignorado, no acredita128**. PIPEWIRE_CONFIG_DIR apuntaba al prefijo privado y excluía el drop-in bajo XDG_CONFIG_HOME. Se conserva la corrida; sus buffers también son470/471.
- `quantum-1024`: observa1024; sirve de repetición de esa condición, sin afirmar que validó el mecanismo original de override.
- `quantum-128-aplicado`: copia completa de la configuración base al directorio privado; solo el daemon recibe ese PIPEWIRE_CONFIG_DIR. Se comprueban clock.rate y clock.quantum/min/max efectivos de metadata settings antes de aceptar la tanda. Clientes, módulos y SPA conservan el prefijo privado. El grafo y los tamaños de callback se vuelven a guardar.
- `recorte-128`: mismo servidor efectivo128; ABBA entre referencia instrumentada32columnas y recorte33columnas.

El primer preflight también rechazó una comprobación de propiedades Core que no representaban los ajustes efectivos; `quantum-128-preflight-fallido.log` y `preflight-128.log` conservan el diagnóstico. La aceptación usa metadata settings más dimensiones observadas. El comportamiento de PIPEWIRE_CONFIG_DIR está documentado en [PipeWire](https://docs.pipewire.org/devel/page_man_pipewire_conf_5.html).

## Resultados

PENDIENTE_RESULTADOS

El primer bloque C contiene1324muestras, pero se genera en microsegundos. No hay una espera de60ms de reloj antes de entregar ese bloque. El prefijo inicial de la frase es859muestras, equivalentes a859000000000/22050ns, unos38,957ms de PCM. Se conserva el índice exacto y se exige que coincida entre eSpeak y PipeWire; en la variante recortada coincide descontando precisamente las muestras omitidas.

La sonda histórica sondea PCM cada1ms cuando no hay datos; el tramo publicación→pull incluye ese sondeo y la planificación. La espera de5ms del productor es contrapresión cuando su anillo está lleno, no un sondeo periódico de órdenes nuevas: estas despiertan al worker con unpark. El tramo aceptación→primera copia agrupa la entrega al anillo, planificación y espera del callback; no se presenta como costo puro del anillo. En estas causas la aceptación inicial efectiva se informa con su bracket.

El remuestreo22050→48000pertenece al grafo; no se aisló su costo interno ni la latencia posterior a nuestro extremo prequeue. No se atribuye una cifra inventada a ese componente y f10.018 continúa parcial en ese alcance. Tampoco se mide aún teclado/foco→voz ni hardware físico.

## Bloques de eSpeak: versión original y paquete Debian

La [versión original1.52.0](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/speech.c#L77) fija min_buffer_length=60; el [paquete Debian1.52.0+dfsg-5](https://sources.debian.org/src/espeak-ng/1.52.0%2Bdfsg-5/src/libespeak-ng/speech.c/#L78) lo cambia a49. El nombre de versión obtenido por espeak_Info no distingue esa diferencia: guardar también paquete y hash de biblioteca.

El primer control asumía el mínimo original y falló: `trozos/metadata.json`,416filas preservadas y `runner-inicial-60.py`. Después de contrastar la fuente Debian se fijó ese contrato explícito y se ejecutaron otros16procesos frescos: `trozos-debian/metadata.json`,416filas aceptadas, cero errores. Cada proceso hace Initialize/Terminate una sola vez y añade una prueba de salud previa; no reinicializa entre pedidos. C se compiló con -std=c11 -O2 -Wall -Wextra -Werror -Wformat=2. Se registran PID, hashes, estados C, identidad de voz, reloj monotónico y CPU del hilo.

Pedidos10/20 producen1081muestras(49ms efectivos),60produce1324y120produce2647. Los tres pedidos pequeños son estables para esta frase/configuración; no son trozos reales de10/20. Las medianas por proceso del primer callback fueron21,06–21,46µs para10/20;21,89–22,43µs para60;59,45–60,35µs para120. CPU de toda la frase:1,444–1,459ms de mediana por proceso. No se demuestra diferencia de CPU útil entre10/20/60 ni significancia estadística. Se mantiene60como elección conservadora compatible con ambas variantes de biblioteca: el cambio de troceado no explica los42ms. F10.020 queda medido y documentado para revisión, sin añadir aún una acreditación al inventario ni cambiar el parámetro productivo.

## Recorte y aceptación

La variante usa un estado por orden en SalidaSintesis: omite exclusivamente i16==0 hasta el primer valor distinto de cero; desde allí conserva íntegro el sufijo, incluidos±1 y todos los ceros interiores/finales. La búsqueda atraviesa callbacks vacíos o totalmente silenciosos. Dos pruebas puras nativas y revisión independiente de Sol comprobaron esos casos. No hay umbral de amplitud ni reserva de memoria en el helper.

El validador de33columnas exige muestras_eSpeak=recortadas+sintetizadas, igualdad de sintetizadas/aceptadas/copiadas con el CSV histórico e índice_eSpeak=recortadas+índice_PipeWire. Para la frase de este ensayo el índice PipeWire debe quedar en cero. Las pruebas digitales no acreditan consonantes o percepción humana. F10.019 sigue parcial y el recorte no entra al producto hasta completar esa evaluación y la verificación de integración correspondiente.

Pasaron232pruebas nativas de los paquetes nuevos de Claude y dos pruebas puras adicionales del recorte; seis controles Python originales, siete del validador de recorte y fixtures positivas/negativas del controlador C. No se presenta ese subconjunto como la suite productiva completa de1603pruebas informada por Claude; no se emitió evidencia de aceptación global para estas copias experimentales. La lista congelada productiva3521no cambia.

## Reproducción y persistencia

`artefactos/instrumentacion.patch` se aplica sobre la base; `recorte-experimental.patch` es incremental sobre la copia instrumentada, nunca directamente sobre el producto. Construir primer_pcm con cargo build --locked --release -p pruebas_extremo_a_extremo --example primer_pcm. Los scripts guardados contienen las rutas concretas y el orden ejecutado; al repetir, usar directorios nuevos y adaptar únicamente esa raíz. La configuración corregida está en artefactos/audio-nulo-ajustado.sh y los controladores de referencia/recorte en sus subdirectorios. Las copias exactas ejecutadas y hashes de todas las fuentes están en evidencia de cierre.

La VM se alcanzó por DNS test-host, HostKeyAlias y StrictHostKeyChecking=yes, usando la clave ya confiada. Raíz remota nueva /home/blindtext/blindtext-f10-20261116.Dx6GJx; no se reemplazaron repositorios, claves o servicios ajenos. Una operación pesada bajo ~/verificar.cerrojo, jobs2, incremental0, nice19 e ioniceidle. La suma SHA256 del archivo base es6256e94134b30d719b27518a42895a0d2b399befc5166dd3a65d79c0869f09c1; se reconstruye con git archive del commit citado, no se guarda otra copia de36MiB en Git.

PENDIENTE_LIMPIEZA
