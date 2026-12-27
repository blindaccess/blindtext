# Primer PCM con la caché eSpeak

En la VM Debian, eSpeak habló a 175 palabras por minuto. Cada
caso tuvo cuatro procesos con ocho rondas de calentamiento y 30
pares medidos por proceso. Se mantuvo la velocidad y se aplicó
un ajuste antes de cada síntesis fría. La repetición inmediata
verificó un acierto. El tiempo va desde que el trabajador toma
la orden hasta la primera muestra no nula que entrega al productor.
La medición termina antes de la salida de PipeWire.

- Rol «botón». Mediana fría de 48,526 µs y p95 de 56,119 µs.
  Con caché, 0,255 y 0,371 µs.
- Estado «marcado». Mediana fría de 60,050 µs y p95 de 77,129 µs.
  Con caché, 0,130 y 0,251 µs.
- Número «siete». Mediana fría de 8,909 µs y p95 de 11,404 µs.
  Con caché, 0,225 y 0,325 µs.
- Letra «a». Mediana fría de 48,340 µs y p95 de 59,131 µs.
  Con caché, 0,175 y 0,245 µs.
- Tecla Return. Mediana fría de 63,532 µs y p95 de 69,392 µs.
  Con caché, 0,131 y 0,149 µs.

Cada trabajador conserva hasta 16 entradas de 32.768 muestras
`i16` y un búfer reutilizable de captura del mismo tamaño.
La prueba real comprobó que el PCM de una repetición coincide
con el original y que se descarta el PCM pendiente tras un corte.
Los ajustes invalidan el contenido acumulado. El banco confirmó
la separación entre texto y tecla con los mismos bytes.

Serie de 1200 mediciones.
Código del banco.
Evidencia Linux.
