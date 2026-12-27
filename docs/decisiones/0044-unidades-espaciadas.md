# 0044: unidades con separador explícito y conservación de espacios

Fecha: 2026-11-15. Escala: ampliación acotada del normalizador f15.005; conserva decisión0040 para unidades contiguas.

Se reconoce una pareja de tokens completos: cantidad entera ASCII con signo opcional pegado y símbolo exacto kg, g, km, m, cm o mm. El separador debe ser una secuencia no vacía compuesta solo por U+0020, U+00A0 o U+202F. Se preserva exactamente antes del nombre de unidad expandido, también cuando la gramática agrega ` de`: `1000000 kg` da `un millón de kilogramos`. Se reutilizan validación de magnitud, signo, nombres, plural y apócope de las unidades contiguas; no se duplica la tabla de seis unidades ni el algoritmo cardinal.

El recorrido agrupa tokens y sus separadores mediante vistas prestadas y una sola mirada al token siguiente. Solo se consume el símbolo después de validar la pareja completa. Los espacios externos se conservan; otras parejas siguen por el normalizador ordinario. No se unen tabulaciones, CR/LF, otros espacios Unicode, decimales, agrupadores, compuestos, mayúsculas de símbolo, subcadenas ni signos separados del número. Rechazar una pareja no obliga a dejar literal su número: i64::MIN conserva su lectura cardinal ordinaria aunque su magnitud queda fuera del formato unidad.

La combinación se habilita en contenido Texto y estilo Palabras. Ruta/Correo/Url mantienen su retorno temprano y Digitos no combina parejas. Un diccionario aplicable al token completo o núcleo de cualquiera de los dos componentes bloquea la pareja; se procesan ambos tokens con la prioridad previa. La puntuación externa usa limites_token y el nivel configurado; la puntuación entre cantidad y símbolo impide unirlos. El contexto nominal de los tokens ordinarios sigue mirando la siguiente palabra, incluso con separadores Unicode o cuando un diccionario bloquea una unidad.

No se crean String ni Vec en el recorrido productivo. La prueba de reservas usa el asignador Rust existente con destino preasignado; incluye parejas, rechazos y fallos de escritura. Se propaga el primer error del escritor y se deja de escribir, sin prometer la misma cantidad de llamadas write_str o el mismo punto de fallo que el scanner anterior. Sigue vigente publicar solo después de Ok: puede quedar un prefijo parcial. Los tests fallan en prefijo, separador y puntuación externa. Las pruebas sintéticas cubren límites, cadenas y espacios extremos; el corpus y proptest de normalización permanecen activos.

La comparación del costo de oraciones sin unidades con el ejemplo existente se guarda aparte en docs/mediciones/2026-11-15-costo-unidades-espaciadas. No es medición de unidades, audio ni latencia del lector. El cambio de scanner afecta texto general, por eso se compara aun sin afirmar una mejora. Aceptación en docs/revisiones/2026-11-15-unidades-espaciadas.

F15.005 sigue parcial: faltan unidades compuestas, decimales y formatos monetarios generales. No se declara conformidad SI universal, ni se cierra fase o hito. No hay puntos nuevos.

Revertir: retirar la mirada de parejas y el tipo validado UnidadEspaciada, restaurar el recorrido previo y mantener las unidades contiguas; retirar sus pruebas y contrato añadido. No cambia archivos del usuario, diccionarios persistentes ni voces.
