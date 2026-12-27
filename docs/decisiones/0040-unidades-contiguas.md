# 0040: cantidades enteras con unidades contiguas

Fecha: 2026-11-14. Escala: funcionalidad acotada del normalizador existente. F15.005 permanece parcial: no se completa el punto ni se suma al inventario.

En texto y estilo de números en palabras se reconoce el núcleo completo formado por un signo ASCII opcional, una cantidad entera ASCII y un símbolo contiguo de este catálogo cerrado y sensible a mayúsculas:

- `kg`: kilogramo o kilogramos.
- `g`: gramo o gramos.
- `km`: kilómetro o kilómetros.
- `m`: metro o metros.
- `cm`: centímetro o centímetros.
- `mm`: milímetro o milímetros.

La magnitud aceptada va de cero a 9223372036854775807 para ambos signos. Se admite `0`, pero no ceros iniciales en cantidades de varios dígitos. Los signos explícitos se leen, incluso en `+0` y `-0`; una magnitud de uno usa singular y las demás plural. Se reutiliza el cardinal masculino: `21km` se lee «veintiún kilómetros». Los múltiplos exactos no nulos de un millón incluyen «de», como `1000000m`: «un millón de metros».

No se reconocen como unidades las fracciones, separadores de millares, notación científica, cantidades fuera de rango, unidades compuestas, sufijos distintos del catálogo ni cantidad y símbolo separados por espacio. El análisis valida el núcleo completo antes de escribir: no expande un prefijo válido de un núcleo inválido. La ausencia de reconocimiento deja continuar el recorrido anterior, que puede transformar el texto según las otras opciones; no promete conservarlo literalmente en todos los casos. Una forma como `1m` se interpreta por su sintaxis sin desambiguar su significado en código u otro contexto.

Los contextos explícitos de ruta, correo y URL delegan antes de los diccionarios y unidades. En texto, los diccionarios de aplicación y global conservan su precedencia sobre el token completo y su núcleo, incluido el silencio. Los signos externos siguen el nivel de puntuación. La separación de emojis se mantiene: los fragmentos ordinarios de un token mixto pasan por el núcleo con contexto nominal aislado; grupos protegidos desconocidos se conservan. Los núcleos que contienen arroba, barra o barra invertida conservan su recorrido previo.

Dentro del núcleo se prueban abreviaturas, fecha y hora; en estilo palabras, importes y luego unidades; después ordinal, número y texto ordinario. En estilo dígitos no se reconocen unidades y se conserva el recorrido anterior. El resultado no vuelve a normalizarse. El escritor propaga el primer error y puede dejar un prefijo escrito; el consumidor debe publicar el destino solo después de `Ok(())`. El análisis y la escritura no construyen cadenas intermedias propias.

Los símbolos y sus fuentes se documentan en la [referencia 17](../referencia/17-unidades-de-medida.md). La entrada contigua se tolera para lectura, sin afirmar conformidad con la notación SI, que separa cantidad y símbolo con un espacio. No se acredita audio, inteligibilidad ni funcionamiento del lector completo.

Revertir: retirar el módulo privado de unidades y su llamada desde el reconocimiento de formatos, conservando el comportamiento anterior de importes, cardinales y normalización. No se modifican datos ni preferencias del usuario.

Ampliación del 2026-11-15: la decisión0044 añade parejas con separador explícito conservado y mantiene este contrato contiguo.
