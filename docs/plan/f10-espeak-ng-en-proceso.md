# f10: espeak-ng en proceso

objetivo: tener una voz real, instantánea y robusta antes de tocar redes neuronales.

crates: `ffi_espeak`, `infraestructura_voz`.

depende de: f09.

terminado cuando: el lector habla con espeak-ng directo, corta y cambia parámetros sin procesos intermedios, y de la orden al primer PCM cumple el presupuesto E5 de [latencia.md](latencia.md), medido.

cantidad de puntos: 24.

## puntos

- f10.001: escribir `ffi_espeak` con la api de la referencia 11.
- f10.002: inicializar sin salida propia, para recibir las muestras por llamada de retorno.
- f10.003: entregar las muestras al anillo en trozos cortos.
- f10.004: cortar con `espeak_ng_Cancel` al subir la generación.
- f10.005: elegir voz de español latinoamericano.
- f10.006: ajustar velocidad, tono y volumen en vivo.
- f10.007: medir el primer audio.
- f10.008: medir la velocidad máxima usable.
- f10.009: evaluar `sonic`, el modo acelerado de espeak-ng.
- f10.010: implementar deletreo y modo fonético.
- f10.011: implementar lectura de teclas con `espeak_ng_SpeakKeyName`.
- f10.012: implementar `espeak_TextToPhonemes` como servicio para las voces neuronales.
- f10.013: medir el costo de fonemizar una palabra y una oración.
- f10.014: agregar el puerto `MotorVoz` con cancelación y trozos.
- f10.015: correr la inferencia en `hilo_voz`.
- f10.016: comprobar si espeak-ng es seguro entre hilos y, si no lo es, aislarlo en uno solo.
- f10.017: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f10.018: Atribuir los 42 milisegundos medidos el 2026-11-13 de la orden al primer PCM: silencio inicial que genera espeak-ng, trozo de 60 milisegundos de `espeak_ng_InitializeOutput`, espera de aceptación, remuestreo y ciclo de audio. Una medición por componente.
- f10.019: Recortar en el `hilo_voz`, sin reservar memoria, el silencio inicial de cada síntesis; medir la ganancia y comprobar con el usuario que no se come consonantes.
- f10.020: Probar trozos de 10, 20 y 60 milisegundos en `espeak_ng_InitializeOutput` y elegir el menor estable, midiendo primer PCM y costo de cpu.
- f10.021: Recortar el silencio final y las pausas entre los segmentos de una misma presentación (nombre, rol, estado), con una pausa mínima configurable.
- f10.022: Sintetizar por segmentos: mandar a espeak-ng primero el nombre, sin esperar a tener la frase completa, para que el primer audio no dependa del largo del texto.
- f10.023: Agregar una caché de audio de espeak-ng para lo repetido (roles, estados, letras, teclas y números cortos), por voz, velocidad y tono, en memoria con tope y expulsión; medir aciertos y ganancia de primer audio.
- f10.024: Medir el primer PCM a la velocidad de habla que usa el usuario, no solo a la velocidad por defecto.
