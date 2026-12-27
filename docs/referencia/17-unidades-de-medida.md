# Referencia 17: símbolos de unidades de medida

## Unidades y prefijos utilizados

El [BIPM](https://www.bipm.org/en/measurement-units/si-base-units) identifica `m` como símbolo del metro y `kg` como símbolo del kilogramo. Sus [prefijos SI](https://www.bipm.org/en/measurement-units/si-prefixes) distinguen las letras minúsculas `k` para kilo, `c` para centi y `m` para mili. La [resolución del CIPM de 1879](https://www.bipm.org/en/committees/ci/cipm/4-1879/resolution-) enumera expresamente `km`, `m`, `cm`, `mm`, `kg` y `g`. La [guía SI del NIST, capítulo 4](https://www.nist.gov/pml/special-publication-811/nist-guide-si-chapter-4-two-classes-si-units-and-si-prefixes), describe las unidades y prefijos.

La [guía SI del NIST, capítulo 7](https://www.nist.gov/pml/special-publication-811/nist-guide-si-chapter-7-rules-and-style-conventions-expressing-values) establece un espacio entre el valor numérico y el símbolo de unidad. Reconocer entradas contiguas como `21km` es una tolerancia de lectura de Blindtext, no una declaración de conformidad de esa escritura con el SI. El contrato acotado está en la [decisión 0040](../decisiones/0040-unidades-contiguas.md).

## Parejas espaciadas del 2026-11-15

La decisión0044 amplía la forma contigua con una pareja de entero ASCII y símbolo exacto, separados solo por una secuencia de U+0020/U+00A0/U+202F. Conserva ese separador y admite puntuación externa con el recorrido previo. Diccionarios de cualquiera de ambos tokens tienen prioridad; contenido explícito de ruta/correo/URL y estilo Digitos conservan su comportamiento. No se unen tabulaciones, saltos de línea, otros espacios, compuestos o decimales; los rechazos siguen por la normalización ordinaria. No representa soporte de todas las unidades. Contrato detallado en [decisión0044](../decisiones/0044-unidades-espaciadas.md).

## Decimales con coma

La decisión0047 amplía el subconjunto anterior con fracción ASCII no vacía y coma decimal: 1,50 kg conserva «uno coma cinco cero kilogramos». El entero sigue acotado a i64::MAX; no se usa coma flotante ni se pierde precisión de la fracción. Singular para magnitud completa uno (también 1,00), plural para las otras. [FundéuRAE: fracciones de la unidad](https://www.fundeu.es/consulta/fracciones-de-la-unidad-1788/) distingue la cantidad exacta uno del resto. La lectura cifra a cifra y aceptar solo coma son decisiones del lector; no se afirma que el punto sea incorrecto. Punto, miles agrupados, exponentes y unidades compuestas continúan fuera de alcance. Los espacios y las prioridades de diccionarios se conservan.

## Superficies, volúmenes y velocidades acotados

Decisión0048 añade únicamente m²/m³/m/s/km/h al catálogo, con concordancia sobre la misma cantidad. El [NIST, capítulo6](https://www.nist.gov/pml/special-publication-811/nist-guide-si-chapter-6-rules-and-style-conventions-printing-and-using) trata cocientes y potencias; [capítulo5](https://www.nist.gov/pml/special-publication-811/nist-guide-si-chapter-5-units-outside-si) documenta h para hora. No es un parser general ni convierte unidades. Se conservan coma decimal, signos, separadores y prioridad de diccionarios/modos; barras y emojis mantienen la frontera de direcciones previa descrita en la decisión.

El mismo catálogo admite `mm²`, `cm²`, `km²`, `mm³`, `cm³` y `km³` con cantidad contigua o espaciada. Por ejemplo, `1cm²` se lee «un centímetro cuadrado» y `1,50 cm³` se lee «uno coma cinco cero centímetros cúbicos». Se conserva la precedencia de los diccionarios.

## Letras que siguen a un número y no son unidades

Desde el 2026-12-25, `A`, `B` y `J` pegadas a un número entero, o separadas
por un espacio, se leen como letras. Así se escriben los departamentos, las
aulas y los grupos: «piso 1B», «aula 12 A», «4 J». Con decimales siguen siendo
unidades, porque un lugar no los lleva: «1,5 A» dice «uno coma cinco
amperios». `V`, `W` y `L` se conservan como unidades en los dos casos.
