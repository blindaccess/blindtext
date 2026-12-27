# f15: texto en español

objetivo: que lo que se diga suene bien en español rioplatense, antes de llegar a la voz.

crates: `dominio`, `mensajes`, `infraestructura_voz`.

depende de: f05.

terminado cuando: el corpus de pruebas pasa, con números, fechas, signos, rutas, código y mezcla de idiomas.

cantidad de puntos: 24.

## puntos

- f15.001: crear un corpus de pruebas con textos reales en español.
- f15.002: separar oraciones y cláusulas para cortar en pausas naturales.
- f15.003: expandir números cardinales y ordinales.
- f15.004: expandir fechas y horas.
- f15.005: expandir monedas y unidades.
- f15.006: expandir abreviaturas comunes.
- f15.007: leer correos y direcciones web.
- f15.008: leer rutas de archivos.
- f15.009: leer identificadores en `snake_case` y `camelCase` separando palabras.
- f15.010: leer símbolos por nivel de puntuación: ninguno, algunos, la mayoría, todos.
- f15.011: cargar los nombres de símbolos unicode en español.
- f15.012: leer emojis.
- f15.013: colapsar caracteres repetidos con su cuenta.
- f15.014: indicar mayúsculas: nada, tono o sonido.
- f15.015: cambiar de voz por idioma con `Locale` y atributo de texto `language`.
- f15.016: detectar palabras en inglés frecuentes en programación.
- f15.017: cargar el diccionario de pronunciación del usuario.
- f15.018: permitir diccionario por aplicación.
- f15.019: ejecutar todo esto sin reservar memoria por palabra en el camino rápido.
- f15.020: medir el costo por oración.
- f15.021: probar con `proptest` que ninguna entrada hace fallar la normalización.
- f15.022: marcar el hito 2.
- f15.023: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.

salen de la revisión de latencia del 2026-11-15, ver [latencia.md](latencia.md). van antes del punto de cierre de la fase, aunque su número sea mayor.

- f15.024: Integrar el costo de normalización a la compuerta de latencia de f01.031, con las series ya guardadas (oraciones, unidades e importes) como línea base y un tope por frase dentro del presupuesto E4.
