# Cancelación del decodificador ONNX de Daniela

Piloto de f12.016 en la VM 201, Debian 13, con Daniela y ONNX Runtime
1.31.1. El mismo binario se usó con y sin la variable de laboratorio
`BLINDTEXT_SONDA_CANCELAR_ONNX`. El parche aplica sobre `d895dff` y
se ensayó en una copia aislada. Un hilo por fase de decodificación
consulta la generación con esperas de 1 ms y pide cancelar las
opciones de ejecución de la orden obsoleta. El codificador queda
fuera del ensayo. La prueba comprobó el pedido de corte para una
orden obsoleta y su ausencia para una vigente.

| Escenario | Configuración base | Cancelación |
| --- | --- | --- |
| Eco antes de la próxima tecla, dos series de 12 a 83 ms | 2/22 | 6/22 |
| Callbacks de eco, incluidas las teclas finales | 4/24 | 8/24 |
| Callbacks en la serie de corte | 12/12 | 12/12 |
| Corte, p50 hasta callback | 12,56 ms | 10,21 ms |
| Corte, p95 hasta callback | 20,22 ms | 20,55 ms |

El eco con cancelación dio 1/11 y 5/11 a tiempo. La diferencia
entre repeticiones y el tamaño de la muestra dejan abierta la
estimación del efecto. Hubo doce pedidos aceptados por serie de
eco y 22 en corte. La marca de aceptación corresponde a la llamada
sobre las opciones de ejecución. Queda por cruzarla con una
inferencia efectivamente en curso. Hubo cero marcas de traza
perdidas en las seis series.

La variante sigue en laboratorio. Quedan pendientes una medición
pareada más amplia, el costo de despertar y crear el hilo, y la
confirmación de su efecto sobre inferencias en curso. El punto
f12.016 ya se había acreditado el 23 de noviembre.

Resumen, parche, [guion](medir.sh) y
trazas del lector. Copia de ensayo en
`/home/blindtext/blindtext-1127-visor.vxC0Q7yq`, con su
`target` limpio.
