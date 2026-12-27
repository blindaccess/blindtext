# parámetros de espeak en el mismo motor

- fecha2026-11-03; vm201 linux x86_64, compilación debug, motor espeak del entorno documentado. ejecución dirigida en ../revisiones/2026-11-03-parametros-voz/nativo/parametros-dirigido.log; suite definitiva en parametros-final.log y manifiesto de304fuentes en parametros-final-fuentes.sha256.
- único ciclo del motor por proceso; ajustar velocidad80, tono60 y después velocidad450, sintetizar la misma frase y drenar todo pcm. resultados:159808 muestras con80 y32302 con450. solicitudes confirmadas después de aplicar c.
- volumen0 genera pcm sin muestras distintas de cero; volumen100 vuelve a generar señal no nula. tono60 se aplica sin error y se confirma; no se midió frecuencia fundamental ni percepción.
- reservas_voz mide solicitudes y consultas de confirmación del llamador con contador: cero reservas en las ventanas delimitadas por el test. no incluye trabajo interno de c ni el hilo de síntesis.
- estos conteos verifican cambios de configuración sobre un motor vivo entre frases. no miden tiempo al primer audio, latencia de corte ni velocidad máxima comprensible. no hay reproducción audible ni backend de salida conectado.
