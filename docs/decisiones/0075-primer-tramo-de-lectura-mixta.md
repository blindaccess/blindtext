# 0075. Primer tramo de lectura mixta

Reemplazada por la [decisión 0130](0130-daniela-measures-her-pace.md) el 2026-12-24.

Daniela arranca «Decir todo» en voz mixta con 10 cuadros y
ajusta los tramos siguientes entre 16 y 128, según la duración
medida de la inferencia y el PCM pendiente. Cuando el texto
contiene menos cuadros, el decodificador toma los disponibles.

En Debian, la comparación alternada registró 0 de 35 ventanas
con huecos de al menos 100 ms para 10/16 y 35 de 36 para 2/64.
Las medianas del primer audio de los botones fueron 146,71 y
147,68 ms con 10/16, y 133,59 y 128,15 ms con 2/64. La reserva
nominal antes del segundo tramo pasó de −232 a −253 ms a −13
a −14 ms. El perfil 10/16 limitó los huecos largos y tuvo el
menor p95 inicial entre los perfiles de la sonda en ambos pases.

Se usa este perfil en las órdenes neuronales de lectura larga
del modo mixto. La navegación de ese modo sigue en eSpeak.
El modo Daniela conserva el perfil 2/64 para sus anuncios y
su eco por síntesis. La continuidad con carga y la latencia de
la máquina de uso habitual requieren sus propias mediciones.

[Medición en Debian](../mediciones/2026-11-28-ritmo-lectura-mixta/README.md).
