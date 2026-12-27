# Piloto de foco con eSpeak y Daniela

Debian x86_64, VM 201, revisión base 1.02.41 y diagnóstico compilado en release
con selección de voz. Ambas corridas salieron con estado 0 y confirmaron el
motor esperado. Se pidieron siete eventos por sesión y un intervalo de 1400 ms.
La copia privada de la sonda envió Insert+Q al final para obtener las marcas y
cerrar el lector normalmente. Una primera corrida con SIGTERM había perdido
las marcas del cierre.

El analizador externo entregó diez asociaciones eSpeak con mediana cruda de
30,21 ms. Descartó las nueve asociaciones de Daniela al detectar audio previo
en la ventana. Quedan revisar esas asociaciones y repetir foco, corte y eco.
Las marcas internas de Daniela sí contienen eventos y primeros cuadros por
causa. El piloto no acredita f12.040.

Resultado del analizador.
Marcas de eSpeak.
Marcas de Daniela.

PCM original y versión temporal del guion en `/tmp/blindtext-f12040.RdexOsBS`
de la VM. Se limpió ese target. El recuento integrado se mantiene en 307/1872.
