# 0049: prefijos ISO de moneda separados de la cantidad

Escala: ampliación acotada de f15.005 sobre el formato de importes existente. Texto común usa USD 21,50 además de USD21,50; no inferir una moneda a partir de $ o del contexto geográfico.

Reconocer únicamente los códigos ASCII exactos ARS/USD/EUR como primer token y su cantidad como segundo, separados por una secuencia no vacía de U+0020/U+00A0/U+202F. El separador se mueve al punto entre la cantidad pronunciada y el nombre de moneda: USD 21,50 → «veintiún dólares estadounidenses con cincuenta centavos». No convertir ni redondear cantidades, y conservar el apócope y el «de» de múltiplos enteros de millón. El formato contiguo sigue usando su espacio ASCII de salida anterior.

Reutilizar el parser existente: signo ASCII opcional pegado a la cantidad, entero sin ceros iniciales salvo0 y magnitud hasta i64::MAX; centavos opcionales de exactamente dos cifras con punto o coma. Mantener nombres/singular/plural y centavos/céntimos existentes. No añadir códigos al final, agrupación de miles, minúsculas ni símbolos monetarios ambiguos. Los rechazos continúan por el recorrido ordinario: ARS 01 produce «ARS cero uno», no exige literalidad del número.

Compartir el cursor de una mirada, la puntuación externa, el control de ambos diccionarios y el conjunto de separadores con unidades. Un enum privado distingue las dos expresiones reconocidas; no añadir un framework ni un nuevo puerto público. Validar todo antes de escribir, conservar sustituciones/silencios y propagar el primer error con posible prefijo parcial. Digitos y contenido Ruta/Correo/Url no agrupan. Prefijos baratos excluyen palabras ordinarias; comprobar el código antes de recorrer separadores de candidatos de moneda desconocidos.

La puntuación final se interpreta como antes: USD 1, puede ser importe entero uno seguido de coma; USD 1,2 conserva un decimal malformado. Puntuación entre código y cantidad impide agrupar. No unir tabulaciones, saltos de línea, otros espacios o tres tokens. Las barras/emojis mantienen sus fronteras previas; no publicar diccionarios ni cadenas temporales en el camino rápido.

Aceptar con pruebas públicas, contador de reservas con control positivo, primer error del escritor, suite Linux completa y costo comparado de texto habitual. F15.005 sigue parcial por otros formatos monetarios/compuestos; no sumar un punto solo por esta ampliación. Revertir el reconocimiento de parejas monetarias y su separación parametrizada, conservando el parser refactorizado y las unidades anteriores.
