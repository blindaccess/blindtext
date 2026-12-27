# 0090: Decir todo distingue una línea vacía del fin del texto

GTK4 devuelve una cadena vacía y un rango de ancho cero en una línea
vacía. En el límite del texto también puede devolver una cadena vacía
o la última línea con un rango que termina en el desplazamiento pedido.
En ambos casos el resultado de `GetStringAtOffset` es ambiguo.

Cuando el rango de línea termina en el desplazamiento pedido, Decir todo
comprueba si ahí queda un carácter con `Text.GetText`. Esa consulta
incluye los saltos de línea y reutiliza el pedido asíncrono de texto.
Con un carácter disponible, la lectura avanza en silencio. Al superar
el límite o si la comprobación devuelve vacío, sigue por la relación de
flujo, cuando existe. Los proveedores que no ofrecen la comprobación
conservan ese salto de objeto.

Un rango que incluye el salto se continúa desde su extremo final. El
control para objetos con una sola línea continúa solicitando la relación
directamente. La unidad de desplazamiento es el carácter informado por
AT-SPI.

[Contrato de rangos AT-SPI](https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/method.Text.get_string_at_offset.html).
