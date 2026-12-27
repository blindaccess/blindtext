# Ajuste de tono de Daniela

El lector y `diagnostico hablar-foco` admiten
`--tono-daniela` de 80 a 125 por ciento. El modo 100
usa el PCM original y evita cargar Rubber Band.

El hilo de Daniela abre `librubberband.so.2` cuando
se solicita un ajuste y prepara R2 mono, en tiempo
real, con relación temporal 1 y tramos de hasta 256
muestras. La biblioteca queda en el límite FFI. Si
el ajuste no se puede iniciar, el montaje aplica la
política de respaldo de Daniela.

El flujo compensa el retraso inicial del DSP y conserva
la cantidad de muestras de entrada. Los clips de
Daniela pasan por el mismo ajuste. Cada orden nueva
restablece el DSP, y la salida sigue la generación del
anillo. Un corte invalida el PCM de la orden anterior.

[Instalación y uso](../entorno/instalar-daniela.md#ajuste-de-tono).
