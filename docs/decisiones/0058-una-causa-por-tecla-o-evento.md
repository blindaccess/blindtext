# 0058: una sola causa por tecla o evento, adoptada por todo lo que provoca

Escala: f01.027, sobre `crates/arranque/src/lector/` (`origen.rs`, `entrada.rs`, `lazo/`, `voz.rs`) y `blindtext diagnostico latencia`.

Problema: cada tipo de recorrido llevaba su propio contador de causas (cambio de foco, corte de la entrada, movimiento del cursor, comandos) y las horas del trabajador de voz llevaban el número de orden del motor. Los números se solapaban (el foco 3 y el corte 3 eran cosas distintas) y una tecla no se podía atar a lo que provocó: no había forma de decir cuánto tardó, desde la tecla, el primer cuadro audible del foco que esa tecla causó. Además, las etapas de continuación y de voz caían en la sección del eco de `diagnostico latencia`, porque la sección se decide por el número de etapa, y le impedían completar causas.

Decisión:

- Un generador atómico (`Causas`) reparte todas las causas del lector. Dos causas distintas nunca comparten número; cero significa «sin causa».
- La tecla es el origen. El hilo de entrada toma la causa del generador al llegar la tecla y la anota en un anillo preasignado (`Tecla`: causa y hora de llegada) antes de cortar la voz, de modo que cada corte, también el que falla, tenga su lugar y el orden coincida con el de los eventos que drena el lazo.
- El lazo recuerda las últimas ocho teclas. El foco, el texto del cursor y los comandos adoptan la causa de la tecla más reciente que llegó hasta un segundo antes de su evento y que nadie reclamó; el eco reclama la de la última tecla. Una tecla provoca una sola cosa: la primera que la reclama se la queda. Sin tecla detrás, la causa es nueva.
- Cada orden de voz queda atribuida a su causa (`SalidaVoz::atribuir`, antes de mandarla): las horas del trabajador (orden tomada, primer pcm, fin) ya no llevan el número de orden del motor sino la causa de la frase.
- `diagnostico latencia` separa la continuación (etapas 121 a 130) y la voz (131 a 140) en secciones propias y agrega una línea `origen_tecla` por etapa: percentiles de lo que pasó desde que llegó la tecla hasta esa etapa, para todas las causas que empezaron en una tecla.

Etapas que llevan la causa de la tecla o del evento que originó la frase: evento recibido, evento filtrado, decisión, foco resuelto, orden a voz, primer pcm escrito, primer cuadro entregado y primer cuadro audible (el recorrido del foco); llegada de la tecla, generación subida y primer cuadro tras el corte; texto insertado, orden a voz y primer cuadro audible del eco; tecla de navegación, cursor recibido, texto recibido, orden a voz y primer cuadro audible del texto del cursor; continuación encolada y su primer pcm; y las tres horas del trabajador de voz.

Límites conocidos:

- La atribución es una heurística de tiempo: el evento del escritorio no dice qué tecla lo provocó. Un foco que llegue menos de un segundo después de una tecla que no era su causa (por ejemplo, un carácter escrito con el eco apagado) adopta esa causa. Con el eco encendido el carácter reclama su tecla y no la deja.
- El lazo atiende los eventos antes que la entrada en cada vuelta; por eso, antes de buscar el origen de un evento, pasa al arreglo de recientes las teclas que el hilo de entrada ya anotó. Solo se pierde la atribución si el evento llega antes que la tecla.
- Un anillo de teclas lleno (256 sin drenar) hace que el lazo dé causas nuevas a los cortes sobrantes y se descoordine con la tecla; no pasa con la voz atendida.
- Las órdenes que no se atribuyen (el saludo y los avisos de arranque) llevan causa cero en las horas de la voz.

Revertir: volver a los contadores por tipo y a `causa = orden` en `anotar_horas_voz`; las secciones nuevas de `diagnostico latencia` quedan sin entrada y no molestan.
