# 0047: cantidades decimales con unidades explícitas

## Contexto

F15.005 ya admite enteros con kg, g, km, m, cm y mm, contiguos o separados según decisión0044. Una cantidad cotidiana como 1,50 kg debe conservar su fracción y sus ceros sin pasar por coma flotante ni reservar una cadena intermedia. La fase sigue parcial: esta ampliación no resuelve unidades compuestas ni todos los formatos monetarios.

## Decisión

Ampliar únicamente esas seis unidades en estilo Palabras y contenido Texto. La cantidad lleva signo ASCII opcional, parte entera ASCII sin ceros iniciales salvo0 y magnitud hasta i64::MAX, una coma y uno o más dígitos ASCII fraccionarios. La fracción se presta del token, sin parsearla a número ni fijar una precisión artificial; el costo es lineal en la entrada y salida. Punto, exponentes, agrupación de miles, dígitos Unicode y compuestos siguen fuera de esta gramática. Reconocer coma es una política acotada del lector rioplatense, no declarar incorrecto el punto decimal en español.

Leer la parte entera como cardinal aislado, decir «coma» y leer cada cifra de la fracción, incluidos ceros finales: 1,50kg → «uno coma cinco cero kilogramos», 21,01 m → «veintiuno coma cero uno metros». No apocopar ante coma ni agregar el «de» de los múltiplos enteros de millón después de la fracción. Usar singular solo si la magnitud completa es exactamente uno (1,00/-1,0); el signo conserva el recorrido existente, incluido -0,00. Para el resto, plural. [FundéuRAE](https://www.fundeu.es/consulta/fracciones-de-la-unidad-1788/) fundamenta singular para cantidad exacta1 y plural para otras cantidades decimales. La lectura cifra a cifra es una política de fidelidad del lector, no una prescripción universal de pronunciación.

Validar cantidad/símbolo completos antes de escribir. Reutilizar el reconocimiento contiguo y espaciado y el formato existente; conservar prioridad de diccionarios de ambos tokens, signos externos, espacios U+0020/U+00A0/U+202F, modos Digitos/Ruta/Correo/Url y propagación inmediata del primer error del escritor. Una pareja requiere ambos tokens reconocidos completos; no añadir unión a través de emojis o tabulaciones.

## Consecuencias y reversión

No se amplía la API pública ni se cambia el contrato entero. Toda fracción visible se conserva; cadenas largas requieren salida proporcional, cuyo límite administra el escritor. No hay audio físico, inteligibilidad ni latencia acreditada por esta decisión. No se marca f15.005 completo. La reversión retira el reconocimiento decimal y sus pruebas de aceptación, manteniendo el parser entero y los seis símbolos existentes.
