# 0107. La respuesta de un pedido se avisa en cuanto se despacha

Fecha: 2026-12-14. Estado: vigente.

## Contexto

Con la decisión 0105, el lazo avisaba al cliente después de despachar
todos los mensajes de una lectura. Una respuesta que llegaba en medio
de una tanda de señales esperaba a que el filtro pasara por las señales
que venían detrás de ella.

## Decisión

`drain_contents` avisa al cliente después de cada mensaje que completa
un pedido. Cuando no hay resultados nuevos, la comprobación es un solo
booleano. La respuesta sale antes que las señales que la siguen en la
misma tanda.

El socket entrega en orden. Las señales que llegaron antes que la
respuesta se filtran primero. Una inundación más rápida que el lazo
llena el búfer del socket, y la respuesta hace cola detrás de lo que
ya está encolado. Eso no se puede adelantar sin leer.

## Evidencia

[Respuesta bajo tormenta](../mediciones/2026-12-14-reply-under-storm/README.md).
