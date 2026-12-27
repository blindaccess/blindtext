# Borrador para integrar por Root

Solo scratch. No se ejecutó el controlador, ningún binario de audio, PipeWire ni compilaciones.

## Firma acordada

- Modo histórico: `medir-primer-pcm.py BINARIO DESTINO_NUEVO` sigue lanzando dos procesos.
- Modo nuevo: `medir-primer-pcm.py --componentes BIN_BASE BIN_TRAZA DESTINO_NUEVO`.
- Orden nuevo ABBA: base-1, instrumentado-1, instrumentado-2, base-2.
- Cada hijo se lanza con solo argv[0], conserva la confirmación `enlazado` por stdin y escribe el CSV histórico de 25 filas en stdout.
- El binario instrumentado recibe `BLINDTEXT_TRAZA_DESTINO` absoluto. No se necesita bandera para instrumentar.
- El controlador usa `traza_componentes.py` para validar el esquema congelado de 32 columnas: 15 marcas, contadores y cinco dimensiones del stream. Solo publica `traza_validada=true` tras contrastar la traza completa con las 25 filas históricas.

## Primera corrida: configuración histórica

Ejecutar dentro de `audio-nulo.sh` sin `BLINDTEXT_AUDIO_QUANTUM`; primero interesa reproducir el valor previo de aproximadamente 42 ms con el quantum observado. Ejemplo de firma, usando rutas absolutas reales al integrar:

```sh
env -u BLINDTEXT_AUDIO_QUANTUM sh scripts/audio-nulo.sh -- python3 scripts/medir-primer-pcm.py --componentes /ruta/bin-base /ruta/bin-traza /ruta/nueva/historica
```

## Matriz de quantum

La celda es un servidor privado nuevo con cuatro procesos ABBA. Dos celdas producen ocho procesos, dos base y dos instrumentados por quantum. No correrlas a la vez: compartirían CPU y alterarían la comparación.

```sh
BLINDTEXT_AUDIO_QUANTUM=128 sh scripts/audio-nulo.sh -- python3 scripts/medir-primer-pcm.py --componentes /ruta/bin-base /ruta/bin-traza /ruta/nueva/q128
BLINDTEXT_AUDIO_QUANTUM=1024 sh scripts/audio-nulo.sh -- python3 scripts/medir-primer-pcm.py --componentes /ruta/bin-base /ruta/bin-traza /ruta/nueva/q1024
```

El override solo crea un drop-in bajo XDG_CONFIG_HOME que `sesion_aislada_preparar` acaba de crear. No cambia PIPEWIRE_CONFIG_DIR, la configuración principal, los módulos ni SPA. Sin variable se conserva el comportamiento histórico. Solo admite las cadenas exactas 128 y 1024. Fija rate 48000 y quantum mínimo=por defecto=máximo; guarda texto exacto en el destino antes de arrancar los procesos medidos. El quantum solicitado no se acredita como observado: Root debe comprobar la medida real en su traza/callback.

## Artefactos y aceptación

- Por proceso: `serie.csv`, `stderr.log`, `estado.json`, `resumen.json`, `grafo-antes.json`, `grafo-enlazado.json`, `grafo-despues.json`; además `traza.csv` en los instrumentados.
- Los snapshots guardan los objetos pw-dump sin reconstruir sus props/params: stream por Client PID, sink nulo, puertos, links, Core y Metadata/settings del servidor privado. Incluyen tiempos de inicio y fin de captura. Después del cierre puede faltar el stream: los IDs anteriores siguen en selección.
- `duracion_enlace_observada_ns` mide desde la captura enlazada hasta observar la terminación del hijo, no el período de un callback.
- Antes de modificar PortConfig/enlaces se verifica el runtime privado, el PID publicado por audio-nulo, dueño y el entorno XDG del proceso servidor en procfs.
- Los procesos tienen plazo fijo de enlace de 10 s, herramienta de 3 s y tanda de 150 s; tras un fallo se conservan sus archivos y se continúa con los restantes. Un fallo da salida final 1.
- El analizador existente exige 25 filas, secuencias/fases correctas, tiempos coherentes y sintetizadas=aceptadas=copiadas>0 por pedido. El fixture valida sus descartes; el validador nuevo debe comprobar también pérdidas de traza=0, causa, marcas obligatorias, pull/aceptación/callbacks, formato/rate/quantum real y desplazamiento de la primera muestra con señal.
- Preparación, primer pedido, cuatro de calentamiento y veinte calientes quedan separados. No fusionar percentiles fríos/calientes ni diferentes procesos/quantum. El primer pedido es inicial tras la guardia de preparación; no significa primer uso absoluto de espeak en el proceso.

Pruebas locales del validador: seis unittest pasaron, incluidos el positivo con carreras válidas y negativos por extremo ausente, relación invertida, ID duplicado, total distinto, índices discordantes, dimensiones inválidas, errores/duplicadas y serie parcial. El controlador tiene 400 líneas, sus funciones y las del validador no superan 50. No se ejecutaron binarios nativos, PipeWire ni VM. Pendiente de Root: integrar y ejecutar las mediciones nativas. No se presenta la comprobación Python como validación de audio real ni medición realizada.
