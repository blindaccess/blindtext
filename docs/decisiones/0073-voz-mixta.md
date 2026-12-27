# 0073. Voz mixta en el lector

La opción `mixta` permite usar eSpeak para el foco, el cursor
y el eco, y Daniela para «Decir todo». Se elige con `--voz mixta`
o con la preferencia `voz = "mixta"`. Si Daniela no se puede
preparar, el lector avisa y continúa con eSpeak.

El trabajador de eSpeak conserva el único dueño de la biblioteca.
Las órdenes de lectura larga le piden IPA con los terminadores
de las cláusulas y entregan el resultado a Piper. Los avisos
rápidos usan el PCM de eSpeak. Ambos motores entregan PCM mono
a la misma frecuencia y comparten el productor de audio
del lector. Si las frecuencias difieren al preparar, el lector
conserva eSpeak y avisa con el mismo respaldo.

El adaptador admite hasta cuatro órdenes pendientes, además
de la activa. Asigna una sola identidad a cada orden aceptada.
Cada inicio o fallo recuperable conserva esa identidad. Un
fallo de IPA o síntesis acaba solo la orden afectada. El inicio
permite pedir otra línea al entrar en el anillo de salida.
Al cortar, se invalidan el audio, los dos motores y las órdenes
en cola. El lazo tira el trozo pendiente y conserva la marca
vigente al retomar.

Se reserva la cola al construirla. La solicitud de conversión
a IPA reutiliza el mecanismo asíncrono de eSpeak e invoca la
reserva de ese mecanismo solo en la preparación de una orden
de lectura larga, fuera del callback de audio y del hilo de
entrada. La síntesis neuronal de la línea siguiente espera a
que el adaptador termine de retirar PCM de la orden activa.
Esta decisión conserva el orden. La continuidad entre órdenes
se puede medir y ajustar por separado.

[Selección original de voz](0072-motor-de-voz-elegido.md).
[Pruebas de voz mixta](../mediciones/2026-11-28-voz-mixta/README.md).
