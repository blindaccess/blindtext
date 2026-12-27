# IPA asíncrono de eSpeak y Daniela

Sonda de f12.037 sobre `bb860db1` en Debian 13. Se agregó
una solicitud de IPA para Daniela a la cola que ya usa el
hilo de eSpeak. Conserva la cancelación, los plazos y el
identificador de petición. La conversión usa los terminadores
de cada cláusula. El consumidor recibe un aviso después de
publicarse el éxito o el fallo.

La prueba real recuperó el IPA de «Hola, ¿cómo estás? Bien.»
con coma, pregunta y punto. También pasaron las pruebas
de adaptación y de cancelación. Se mantuvo un único dueño
de eSpeak durante toda la corrida, con un trabajador Piper
separado que recibió el IPA adaptado.

Para cuatro órdenes largas de Daniela, se encoló además una
letra en eSpeak. El PCM de eSpeak estuvo disponible en
1,08–1,12 ms desde el inicio de su consulta. El primer PCM de
Daniela llegó a los 504–811 ms del inicio de cada medición.
Después de obtener el primer cuadro se cortó Daniela y la
siguiente lectura devolvió cero muestras de la orden cortada.
Las mediciones leen PCM de los motores en memoria.

Para repetir el caso, aplicar el parche de la cola
y el parche de entrada IPA
en una copia privada. Copiar [la sonda](sonda.rs) a
`crates/pruebas_extremo_a_extremo/examples/sonda_ipa_y_voz.rs`
y ejecutar `cargo run --locked -p pruebas_extremo_a_extremo --example sonda_ipa_y_voz`
con `BLINDTEXT_ORT` y `BLINDTEXT_VOZ` configuradas.

Queda combinar el audio con una cola e identidad de orden
comunes, llevar la selección al lector y probar la salida real.
Primer PCM y pruebas.

Copia de la sonda en `/home/blindtext/blindtext-1127-ipa-cola.2DOWfk2V` de la VM, con target limpio.
