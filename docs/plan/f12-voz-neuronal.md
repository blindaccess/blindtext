# f12: voz neuronal

objetivo: voz neuronal en proceso, transmitida por partes y cancelable. con f13, f14 y f15 forma el hito 2.

crates: `ffi_onnxruntime`, `infraestructura_voz`.

depende de: f10.

terminado cuando: `es_AR-daniela-high` lee con primer audio medido y corte inmediato, sin python ni procesos extra.

cantidad de puntos: 44.

## puntos

- f12.001: escribir `ffi_onnxruntime` con carga dinámica de `libonnxruntime.so`.
- f12.002: fijar onnx runtime 1.31.1 o la vigente.
- f12.003: crear `OrtEnv` con hilos globales controlados.
- f12.004: crear sesión con `intra_op` ajustable y optimización completa.
- f12.005: cargar pesos por `mmap` con páginas grandes.
- f12.006: bloquear pesos en memoria.
- f12.007: apagar la telemetría de onnx runtime.
- f12.008: descargar `es_AR-daniela-high` con suma de verificación fija.
- f12.009: partir la voz con `split_voice_for_streaming` en un paso de instalación aparte.
- f12.010: leer `model.onnx.json`: tabla de fonemas, frecuencia y parámetros.
- f12.011: convertir fonemas a identificadores.
- f12.012: correr el codificador.
- f12.013: correr el decodificador en trozos con solape, como `docs/STREAMING.md`.
- f12.014: hacer el primer trozo chico y ajustar el resto según la velocidad medida.
- f12.015: cortar entre trozos al cambiar la generación.
- f12.016: cancelar una inferencia en curso con `RunOptions`.
- f12.017: remuestrear a la frecuencia de salida.
- f12.018: ajustar velocidad con `length_scale`.
- f12.019: ajustar tono.
- f12.020: correr una inferencia de calentamiento al arrancar.
- f12.021: medir primer audio por largo de frase.
- f12.022: medir factor de tiempo real.
- f12.023: ajustar cantidad de hilos midiendo, sin suponer.
- f12.024: probar `session.intra_op.allow_spinning` solo mientras se habla.
- f12.025: portar el flujo a kokoro con la exportación de transmisión.
- f12.026: probar supertonic 3 desde sus pesos archivados.
- f12.027: comparar calidad en español con el usuario.
- f12.028: implementar caché de fonemas por palabra.
- f12.029: implementar caché de audio de frases cortas.
- f12.030: generar el paquete prerenderizado por voz: letras, dígitos, signos, roles y estados.
- f12.031: mapear ese paquete a memoria.
- f12.032: implementar la síntesis especulativa de vecinos en `hilo_especulacion`.
- f12.033: cortar la especulación en cuanto llegue trabajo real.
- f12.034: medir cuánta especulación acierta y cuánto gasta.
- f12.035: estirar el audio en tiempo para velocidades que el modelo no alcanza.
- f12.036: cambiar a espeak-ng por encima de un umbral de velocidad.
- f12.037: permitir voz rápida en navegación y neuronal en lectura larga.
- f12.038: registrar la licencia de cada voz.
- f12.039: comparar el flujo propio contra `libpiper`, como referencia de calidad.
- f12.040: medir los escenarios de f01 con voz neuronal.
- f12.041: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f12.042: Elegir el tamaño del primer trozo del decodificador para cumplir el objetivo de primer audio, y medir el percentil 99 con las variantes `high`, `medium` y `low`; si `high` no cumple en navegación, usar una menor ahí.
- f12.043: Fijar los hilos de inferencia a núcleos de rendimiento y medir contra núcleos de eficiencia y contra dejarlo libre, en el i5-1240p; evitar migraciones en medio de una frase.
- f12.044: Medir el primer audio tras 1, 10 y 60 segundos sin hablar, y adoptar un latido de calentamiento solo si mejora el percentil 99 con un costo de energía medido.
