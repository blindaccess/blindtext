# 0102. Agrupar la salida de terminal entre tandas

Fecha: 2026-12-06. Estado: vigente.

La salida de una misma terminal puede llegar en varias señales
`TextChanged` y repartirse entre vueltas del lazo. BlindText reúne
palabras durante 45 ms desde el último fragmento. Cada ráfaga
vence a más tardar 120 ms después del primer fragmento. El plazo
entra en el punto único de espera del núcleo. Los fragmentos de
otra terminal quedan fuera y los cambios de foco descartan el
texto pendiente del objeto anterior.

Cuando el motor tiene una nueva orden después de terminar una
locución, el consumidor vuelve a pedir PCM. El banco de terminal
comprueba el audio de la ráfaga y el de una salida posterior.

Cada locución conserva palabras completas hasta los 256 bytes.
El búfer está reservado en el lazo. La política de recuperación
al superar el ritmo de la voz forma parte de `f25.016`.

El usuario prohíbe comentarios nuevos en el código. Las guías de
cierre de los símbolos nuevos se registran como excepciones
en el trinquete. Se conservan los topes y las demás compuertas.

Para revertir, restablecer la locución por tanda, retirar el plazo
de la espera y actualizar las excepciones de los símbolos nuevos.

La terminal espera a que la voz y su motor queden disponibles.
Conserva una sola frase pendiente y, si se llena, retiene las
últimas palabras que caben. Así la salida sostenida no acumula
órdenes de síntesis. El productor de voz y el callback despiertan
al lazo, que vuelve a comprobar el plazo vencido.

Control corta la voz con la política de teclado existente y
vacía la frase de terminal todavía pendiente. El búfer del
proveedor conserva su texto y la revisión plana puede leerlo.
La locución automática se despacha después de drenar el teclado.

`salida-terminal-adaptativa` se configura con `blindtext config
poner`. Con `si`, la pausa tras el primer fragmento sigue el
intervalo entre vueltas con contenido nuevo, entre 20 y 85 ms.
Al llenarse el búfer se conserva el final. Con `no`, la pausa
es fija y la frase conserva el comienzo. El tope de 120 ms y la
espera de disponibilidad de la voz rigen en las dos opciones.
