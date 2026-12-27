# Tablas exhaustivas por rol fuera de los topes de función

Las tablas que dan un texto por cada variante de `dominio::Rol` (la voz en `texto_rol` y la abreviatura braille corta en `abreviatura_corta`) son un `match` sin comodín sobre las 131 variantes. Superan el tope de 50 líneas y el de complejidad 10, pero no contienen lógica: cada brazo devuelve una constante.

Motivo: el `match` sin comodín obliga a escribir el texto de un rol nuevo; el compilador lo exige. Partir la tabla en varias funciones solo es posible con un comodín, que perdería esa garantía.

Consecuencias: estas funciones quedan como excepción registrada en `docs/estandar/congelado.json`. Una función de tabla no puede sumar condiciones ni llamadas: si alguna vez necesita lógica, esa lógica va en otra función.

Reversión: si Rust permite partir un `match` exhaustivo sin comodín, o si los roles pasan a un arreglo indexado por discriminante, se quita la excepción.
