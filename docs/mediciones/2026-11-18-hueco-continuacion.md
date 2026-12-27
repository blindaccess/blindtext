# El hueco de ~160 ms entre la primera parte y la continuación (f10.021)

Fecha: 2026-11-18. Medido en la VM de pruebas (Debian 13, kernel 7.2.12, i5-1240P, 4 vCPU) con el binario release de la rama `deepseek`, GNOME Shell 48.7 headless y PipeWire 1.6.11 con sumidero nulo. Datos en `2026-11-18-hueco-continuacion/`.

## Resumen

Entre el último sonido de la primera parte de un foco y el primero de la continuación hay **160 ms de ceros exactos** en el audio del sumidero (147 a 196 ms según la fila). El hueco no cambia con:

- la pausa final en 0 o 120 ms (con 400 sí manda la pausa: 398 ms);
- el adelanto de audio, con 512 o 48.000 muestras;
- el tamaño del anillo de voz, con 64 o 512 bloques;
- la cola del motor, que es de 7 ms.

La continuación se encola unos 4,1 s antes de ese hueco y el motor entrega el primer pcm de una orden 1 ms después de pedirla, así que las hipótesis de encolado tardío y de arranque de espeak quedan descartadas con datos. El origen del hueco queda del lado del lazo o del trabajador de voz, y para separarlo hace falta una marca dentro del trabajador (hoy el marcador vive en `arranque` y el trabajador en `infraestructura_voz`): es un cambio de diseño, así que este punto se frena acá y se informa, según lo pedido.

## Las marcas nuevas

- `continuacion_encolada` (etapa 121): la segunda parte entró a la cola del motor de voz.
- `continuacion_primer_pcm` (etapa 122): el anillo de audio aceptó las primeras muestras de la segunda parte. Se detecta en el motor con el paso a una orden distinta, expuesto como función libre (`tomar_nueva_orden`), sin sumar métodos públicos al tipo.
- `voz_orden_tomada`, `voz_primer_pcm` y `voz_fin` (etapas 131 a 133): las horas del trabajador de voz, una por orden y con el número de orden como causa. Se guardan en un registro fijo dentro de `infraestructura_voz` (tres contadores atómicos y el número de orden por ranura, con la base del motor), sin reservar memoria por foco; el lazo las convierte en marcas al cerrar.

## Cómo se midió

- Receta de flecha en lista del hito 1, 12 flechas por serie, con el binario release y los marks nuevos; series base (dos), `--adelanto 0`, `--adelanto 512`, `--adelanto 48000` y anillo de voz de 512 bloques.
- El hueco se mide sobre el PCM crudo del sumidero como la corrida de ceros exactos más larga entre 3,0 y 5,2 s después de cada flecha. La medición anterior por correlación del texto de la posición quedó descartada para esta cifra: la plantilla también coincide con el "N de la lista" de la primera parte y devuelve posiciones falsas dentro de ella (se ve en que el "arranque" cae sobre una cola de la primera parte y no sobre un ataque).
- El arranque por orden del motor se mide con `grabar_recorte_wav --presentacion`, que informa de `iniciar` a la primera muestra publicada para la primera parte y para su continuación.
- La hora de las marcas se pasa al reloj del audio con el desfase estimado por votación entre las teclas externas y `tecla_llegada`, como en las mediciones anteriores.

## Resultados

Corrida de ceros exactos entre las dos partes, 12 flechas por serie (el binario final y las variantes sobre el mismo código de audio):

- Base final (pausa 0): 160 ms (147 a 196).
- Sin recorte final (cola de 7 ms): 160 ms (147 a 196).
- Pausa 120: 160 ms (147 a 196).
- Pausa 400: 398 ms (398 a 398).
- `--adelanto 0`: 160 ms (147 a 196).
- `--adelanto 512`: 160 ms (147 a 196).
- `--adelanto 48000`: 160 ms (147 a 196).
- Anillo de voz de 512 bloques: 160 ms (147 a 196).
- Giro del lazo con `--giro-us 5000`: 160 ms (147 a 196).

Marca contra el fin de la primera parte (el comienzo de la corrida de ceros), corrida base:

- `continuacion_encolada`: 4.098 ms antes del fin (mediana; entre 4.006 y 4.189 en las 12 flechas); con `--adelanto 0`, 4.104 ms antes.

El trabajador, con las horas nuevas (12 pares de órdenes por serie, la primera parte y su continuación):

- toma la continuación 0,0 ms después de terminar la síntesis de la primera parte (máximo 0,9 ms);
- produce el primer pcm de la continuación 0,0 ms después de tomarla (máximo 0,1 ms);
- la primera parte tarda 2,4 s de trabajador en sintetizarse, así que la continuación ya está producida unos 1,7 s antes de que termine el audio de la primera parte.

El lazo, con la marca nueva:

- escribe el primer pcm de la continuación 746 ms después de que el trabajador lo produjo: es el fondo del anillo de voz (64 bloques de 256 muestras a 22.050 Hz, 0,74 s), no una demora del lazo;
- esa escritura cae unos 3,15 s después del primer cuadro audible de la primera parte, es decir, unos 0,9 s antes de que la primera parte termine de sonar.

Arranque por orden del motor (ejemplo, pausa 0): 1 ms para la primera parte y 1 ms para la continuación, en las tres presentaciones.

## Hipótesis descartadas

- Encolado tardío: descartada. La continuación entra al motor 4,1 s antes del fin de la primera parte.
- Arranque de espeak de la orden siguiente: descartada a nivel del motor. `iniciar` a primer pcm tarda 1 ms, también para la orden que sigue.
- Adelanto de dos ciclos o anillo de audio lleno: descartada. Con 512 muestras y con 48.000 el hueco es el mismo; con el anillo de voz más grande, también.
- Cola del motor: descartada. La cola es de 7 ms y el hueco no cambia con el recorte.
- Espera del lazo (giro y despertar): descartada con el giro de 5 ms, que no cambia el hueco. El informe de audio tampoco marcó una subcorrida durante el hueco, así que el silencio no se parece a una falta de muestras en el callback sino a ceros que vienen en el pcm.

## Lo que los datos no explican

El trabajador queda descartado con sus propias horas: produce la continuación al instante y casi dos segundos antes de que haga falta. El lazo también la escribe: la marca del primer pcm de la continuación cae 0,9 s antes de que la primera parte termine de sonar, y el retraso de 746 ms desde la producción es el fondo del anillo de voz. La sospecha de `voz.rs` (que el lazo deje de retirar trozos al ver el fin de la primera síntesis) no se sostiene en este recorrido: con la continuación ya encolada, el motor no queda sin actividad (`sin_actividad` exige que el último fin visto alcance la última orden), la voz sigue activa y el lazo retira y escribe la continuación.

## El adelanto y los ceros, medidos con contadores

El productor de audio y el callback ahora cuentan lo que el documento anterior no podía ver:

- `profundidad_maxima` y `profundidad_continuacion` (muestras escritas menos retiradas por el callback): **960 muestras** en las dos series, o sea 43,5 ms a 22.050 Hz. Es exactamente el límite de dos ciclos configurado, y también es el valor al escribir el primer pcm de la continuación. El adelanto **sí se cumple con una orden encolada detrás de otra**: el 0,9 s que había medido era el retardo del camino de observación (el monitor del sumidero), no el productor.
- `bloques_en_cero`: 2.867 bloques de 64 muestras en una serie (8,3 s); el trabajador publicó 605 bloques de 256 en cero (7,0 s). La diferencia es el redondeo de bloques: los ceros que entran al anillo de audio vienen del pcm del trabajador, no de un relleno del lazo.
- `muestras_de_relleno`: 230.055 muestras (10,4 s) en una serie, con `subcorridas=0`: son los silencios naturales entre filas (la voz termina y el callback rellena), no huecos dentro de una frase.

La voz vuelve a avanzar si el motor tiene una orden pendiente aunque la anterior haya terminado (función libre `sin_actividad` y `SalidaVoz::reactivar`), como defensa contra la sospecha del lazo. Medido antes y después con la misma receta, el hueco de 160 ms no cambia (160 ms, 147 a 196, en las dos series de cada lado): la voz no estaba inactiva en el empalme y el hueco no está en el lazo.

## El volcado del pcm del trabajador: dónde están los ceros

Con `BLINDTEXT_VOLCAR_VOZ=RUTA` (diagnóstico apagado por omisión; el trabajador copia a un búfer reservado al arrancar y lo escribe al cerrar) se volcó el pcm real de una corrida de flecha: 29 órdenes, 1.576.754 muestras.

- El empalme entre una orden y la siguiente **no tiene silencio**: la cola de cada orden y la cabeza de la siguiente dan 0,0 ms de ceros exactos, en las 29 órdenes.
- La corrida de 160 ms de la medición del sumidero no está entre las dos órdenes: está **dentro de la continuación**, a unos 880 ms de su comienzo, con 163 a 199 ms de ceros exactos.
- Es la **pausa de cláusula que espeak hace en la coma** que separa los segmentos de la continuación (la continuación junta el estado y la posición: "elegido, tres de cuarenta" o el texto que corresponda). La primera parte tiene la misma pausa en su propia coma, a ~2 s.

O sea: el hueco de 160 ms que se venía midiendo no es un hueco entre la primera parte y la continuación, sino una pausa de cláusula natural dentro del texto de la continuación. El recorte final no la toca a propósito (solo recorta ceros al final de la orden y conserva los interiores), y el arranque "tardío" que se medía por correlación era el comienzo de la subfrase de la posición, después de esa pausa.

## Conclusión del motor

El motor entrega las dos órdenes pegadas (0 ms en el volcado), el adelanto se cumple (960 muestras) y los 160 ms son una pausa de cláusula de espeak dentro de la continuación, natural y deliberada. Las banderas de `espeak_Synth` son las mismas para toda orden (UTF-8, sin `espeakENDPAUSE`) y los dos recortes se aplican igual a una orden `Encolar` que a una `Interrumpir`: el volcado muestra las colas y cabezas en cero. No hay defecto que corregir: el hueco queda como está.

## Conclusión

El hueco de ~160 ms es real y estable, y no es la cola del motor, ni la pausa configurada, ni el adelanto, ni el tamaño del anillo de voz, ni el arranque de espeak. La continuación se encola con segundos de anticipación. El tramo que falta atribuir está entre el trabajador de voz y el sumidero, y para medirlo hay que instrumentar el trabajador: se frena y se informa, según lo pedido para los cambios de diseño.

## Reproducción

1. `scripts/vm.sh sincronizar` y en la VM compilar `cargo build --release -p arranque --bin blindtext` con `flock ~/verificar.cerrojo` y `nice -n 19`.
2. `flock ~/verificar.cerrojo scripts/medir-externo-foco.sh --sujeto blindtext --escenario flecha --eventos 12 --binario RUTA/blindtext --salida PREFIJO` (con `--opciones "--adelanto 0"` y demás variantes).
3. Sobre `PREFIJO.pcm` (crudo del sumidero) medir la corrida de ceros exactos más larga entre 3,0 y 5,2 s después de cada flecha de `PREFIJO.teclas`.
