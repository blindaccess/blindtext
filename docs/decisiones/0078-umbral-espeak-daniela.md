# Selección de eSpeak por encima de un umbral de Daniela

El lector y `diagnostico hablar-foco` admiten
`--umbral-espeak-daniela` de 50 a 300 por ciento
nominal. Si la voz solicitada incluye a Daniela y su
velocidad nominal supera el umbral, el montaje elige
eSpeak antes de cargar los modelos neuronales. La
igualdad conserva la voz elegida. Sin umbral se
conserva la política anterior.

La selección es para toda la sesión. En mixto se
aplica tanto a navegación como a lectura continua.
El cambio es una elección de configuración. Si
Daniela se elige y falla su preparación, sigue el
respaldo habitual con aviso.

La primera orden de eSpeak ajusta su velocidad con
la misma cola que usan el saludo y el texto. El
valor de referencia es 175 palabras por minuto a
100 por ciento, redondeado y acotado entre 80 y
450. Elegir eSpeak directamente usa sus ajustes
habituales. Esta relación es nominal. La prueba de
escucha servirá para recomendar un umbral.

[Uso](../entorno/instalar-daniela.md#umbral-de-velocidad-para-espeak).
