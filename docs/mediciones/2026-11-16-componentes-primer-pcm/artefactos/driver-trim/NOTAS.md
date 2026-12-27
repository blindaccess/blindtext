# Experimento de recorte del prefijo cero exacto

Copia nueva. No modifica el runner original de 32 columnas ni código canónico.

## Firma

```sh
sh /private/tmp/blindtext-f10-runner-trim/scripts/audio-nulo.sh -- python3 /private/tmp/blindtext-f10-runner-trim/scripts/medir-primer-pcm.py --comparar-trim /ruta/bin-instrumentado32 /ruta/bin-trim33 /ruta/destino-nuevo
```

Orden ABBA: base-1 (referencia instrumentada), instrumentado-1 (recorte), instrumentado-2 (recorte), base-2 (referencia instrumentada). Ambos binarios reciben BLINDTEXT_TRAZA_DESTINO absoluto. Cada rama usa su esquema exacto: 32 columnas para referencia y 33 para recorte. El campo estado.instrumentado es verdadero en las dos; recorte_prefijo distingue la variante.

El controlador de esta copia usa la firma --comparar-trim. El controlador original conserva --componentes y su semántica previa.

## Aceptación del recorte

- Se mantienen los eventos, relaciones causales, dimensiones y controles del validador original.
- Se añade al final recortadas_iniciales.
- muestras_espeak = recortadas_iniciales + sintetizadas.
- primera_senal_espeak_indice = recortadas_iniciales + primera_senal_pipewire_indice.
- En la frase de este experimento se exige primera_senal_pipewire_indice = 0.
- sintetizadas = aceptadas = copiadas y coincide con el CSV histórico, después del recorte.
- Se informa por separado el prefijo fuente retirado y los ceros del PCM conservado. No comparar totales PCM entre variantes como si debieran coincidir: el recorte reduce ese total.

## Revisión del helper Rust

Inspección de salida_sintesis.rs::recortar_prefijo y sus dos pruebas, en la copia /private/tmp/blindtext-traza-espeak-trim:

- El estado buscando_senal nace verdadero por SalidaSintesis, que se crea para cada orden.
- Mientras busca, take_while con igualdad i16 == 0 omite exclusivamente ceros exactos. No aplica umbral y conserva amplitudes +1 y -1.
- Callbacks vacíos o completamente cero mantienen el estado. El prefijo puede cruzar varios callbacks.
- Al encontrar la primera muestra distinta de cero, conserva desde esa muestra todo el sufijo y desactiva la búsqueda. Los ceros posteriores, incluso en callbacks enteros, pasan intactos.
- Solo devuelve un slice prestado y cambia un bool; no añade memoria, bloqueo ni copia en el helper.

No encontré un defecto concreto en ese recorrido experimental. La garantía demostrable es conservación numérica del sufijo. No se hizo evaluación perceptual ni se acredita por ello conservación de consonantes en una prueba humana, de prosodia general o de marcas fonéticas externas.

## Verificación local

Siete unittest Python pasaron: positivo de carreras válidas, percentiles, eventos ausentes/invertidos, IDs/conteos/índices/dimensiones, CSV parcial, prefijo cero y prefijo de 859 cuadros cruzando bloques. Los negativos verifican también recorte inconsistente y conservación de señal en un offset PW distinto de cero.

No se ejecutaron binarios de audio, Rust, compilaciones ni VM desde esta tarea. Root ejecuta las comparaciones nativas. El extremo sigue siendo observación del callback antes de queue_buffer, sin latencia física.
