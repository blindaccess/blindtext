# Estados AT-SPI en el diagnóstico y en «Decir todo»

Se verificó el lector de Blindtext en Debian con el proveedor AT-SPI de
`scripts/banco-aplicacion-falsa.py` y un bus D-Bus privado. La evidencia registra
la salida de los diagnósticos y las consultas de texto observadas en el proveedor.
Los ejemplos del árbol recorren las rutas por lotes y por propiedades individuales.

| Puntos | Comprobación |
| --- | --- |
| f17.001 y f17.032 | El diagnóstico de árbol consultó los hijos de un contenedor ordinario. Omitió los hijos del contenedor que gestiona sus descendientes, con controles adicionales para estado ausente e inválido. |
| f17.002 | Ante dos candidatos enfocados, el diagnóstico de foco prefirió al descendiente de la ventana activa. Sin ventana activa, usó el primer candidato. |
| f17.009, f17.012, f17.026 y f17.031 | El foco simulado exigió un objeto enfocable, habilitado, visible y en pantalla. El proveedor ofreció candidatos sin cada una de esas condiciones. |
| f17.027 | «Decir todo» anunció las mismas dos frases, una vez cada una y sin marcas perdidas. Con el estado de línea única consultó dos desplazamientos, frente a cuatro con el comportamiento de respaldo. |
