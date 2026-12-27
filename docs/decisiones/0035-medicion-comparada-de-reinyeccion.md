# 0035: medición comparada de reinyección

Fecha: 2026-11-14. Se mide el recorrido software de dispositivos virtuales propios en una VM, sin activar el respaldo sobre hardware físico.

Se comparan dos rutas en el mismo hilo: uinput→captura evdev y uinput→captura evdev→ReinyectorTeclado→otro uinput→captura evdev. Ambas parten de fuentes nuevas en reposo y se capturan antes de emitir. Inicio justo antes de encolar la tecla en uinput; fin después de leer su informe completo de dos eventos. Se incluyen envío, lectura, llamadas del motor y planificación durante ese intervalo. La preparación de dispositivos y la escritura del CSV quedan fuera.

Un Instant común por proceso produce offsets en ns. No se restan marcas de input_event, tiempos entre procesos ni relojes de pared. Los informes conservan código, valor y orden, con comprobación de cola vacía antes/después. Los errores invalidan la corrida entera. Dos procesos independientes alternan el orden de ambas rutas por par; cada uno usa veinte pares de calentamiento y quinientos pares medidos, con press/release para tres códigos.

Se informan distribuciones por ruta y diferencias entre muestras homólogas vecinas; las diferencias negativas se conservan. Alternar reduce sesgo de orden, pero no elimina ruido ni demuestra causalidad de cada diferencia. No mide demora del hilo de entrada real, compositor, aplicación o teclado físico, ni asegura un plazo bajo otra carga. Tampoco completa la reinyección productiva: el traspaso de estado físico sigue pendiente.

Datos, identidad del binario, método y percentiles por rango más cercano están en `docs/mediciones/2026-11-14-reinyeccion`. Un validador independiente exige el conjunto completo y rechaza pérdidas, secuencia, tiempos o formato incoherentes. Se reutiliza el cálculo discreto del validador de primer PCM, conservando sus pruebas. [Uinput en la documentación del kernel](https://docs.kernel.org/input/uinput.html).

Revertir: retirar únicamente sonda, validador y datos de esta comparación. El motor de reinyección conserva su contrato y sus pruebas funcionales anteriores.
