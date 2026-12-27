# Interrumpir una decodificación de Daniela en curso

El corte sigue avanzando la generación de voz. El
trabajador de Daniela registra antes de decodificar
el mando de terminación de la orden. Un monitor
estacionado se despierta al avanzar la generación
y pide a ONNX Runtime que termine la ejecución
si el mando pertenece a la generación anterior.

El monitor posee el mando mientras llama a ONNX.
El cierre del monitor se une al cierre del runtime
y conserva su vida útil. El lazo que solicita el
corte solo avanza la generación y despierta al
monitor. La publicación conserva el descarte por
generación aunque ONNX tarde en observar el pedido.

Se conecta el corte de la decodificación en curso.
La codificación continúa hasta su comprobación de
vigencia. Los clips del paquete y los aciertos de
caché siguen usando el mismo anillo.

[Medición del corte](../mediciones/2026-11-28-corte-onnx-activo/README.md).
