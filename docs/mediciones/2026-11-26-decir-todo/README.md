# Decir todo y preparación de voz mixta

Debian 13, VM 201, Rust 1.100.0. Se hicieron dos pruebas distintas de
f12.037. El modo mixto sigue pendiente.

## Admisión de líneas

Se verificó `c64d0f0` con el lector real, eSpeak y GNOME privado.
El recorrido existente
volvió a producir las 17 frases esperadas. Después se repitió con una
línea de espacios y tabulador entre «linea uno» y «linea tres».
Decir todo leyó ambas y las tres de relleno, una vez cada una. El
único cambio de la secuencia fue el anuncio del cursor tras cortar
la lectura. El esperado del arnés tenía «en blanco» en ese punto y el
cursor dijo el contenido de la línea modificada.
Secuencias verificadas.

La prueba aislada de transición ejecutó el normalizador real y los métodos
del lazo con voz y AT-SPI simulados. En la base hubo dos fallos de tres.
Con el arreglo pasaron los tres casos, que cubren admisión, salto de una
línea normalizada vacía y detención ante cola llena o texto rechazado.
El trabajador todavía comunica el inicio con un booleano compartido.
Queda ligar ese aviso a la orden y a la generación de la línea que espera.

## Un dueño de eSpeak para PCM e IPA

La sonda preparó eSpeak una sola vez. Alternó cuatro síntesis reales de
«foco» y «eco» con la extracción del mismo texto para Daniela.
Cada síntesis entregó señal. Se conservaron el IPA, los terminadores
de coma, pregunta y punto, y su adaptación a las cláusulas de Piper.
Se comprobó igualdad con la extracción inicial tras cada síntesis.

Resultado.
[Código de la sonda](dueno_mixto.rs).

Para reproducir, copiar `dueno_mixto.rs` a
`crates/pruebas_extremo_a_extremo/examples` en una copia privada de
`4f775b1` con la extensión de terminadores de eSpeak. Ejecutar
`cargo run --locked -p pruebas_extremo_a_extremo --example dueno_mixto`.
La sonda es secuencial. El solapamiento con ONNX y el descarte de
resultados al cortar requieren la siguiente prueba.

Las trazas nativas quedaron en
`/home/blindtext/blindtext-1126-decir-todo.VTqfu2xM` y
`/home/blindtext/blindtext-1126-clausulas.KTjjHNDV`. Se limpió cada target.

## Síntesis eSpeak mientras trabaja ONNX

Una sonda adicional usó un dueño eSpeak para IPA y PCM. El trabajador
ONNX recibió la frase ya fonemizada. Se midieron primero 20 síntesis
eSpeak solas y luego se repitió la síntesis mientras el trabajador
recorría la frase larga. Las tres series registraron entre 26.656 y
27.021 intervalos eSpeak íntegramente dentro de la medición neuronal.
Los p50 de síntesis dentro de ese intervalo fueron de 0,232 a 0,235 ms
frente a 0,202 a 0,225 ms en los controles. El intervalo neuronal
abarca codificador, decodificador por cuadros y entrega de PCM en
memoria. Es una prueba de solapamiento. Quedan el ritmo de teclas,
la cancelación y una salida de audio común.

Resumen y huellas.
Parche privado de la sonda.
Las trazas completas quedan en
`/home/blindtext/blindtext-1126-solapamiento.y7xgwrwB`. Se limpió
el target. Para repetir, aplicar con `patch -p0` sobre `4f775b1` y
ejecutar el ejemplo `solapamiento_piper` de `infraestructura_voz`
con la biblioteca ORT, el JSON y los dos grafos ONNX.
