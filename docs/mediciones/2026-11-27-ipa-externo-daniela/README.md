# IPA adaptado con un solo dueño de eSpeak

Piloto sobre `2aa608a` en Debian 13, con ONNX Runtime 1.31.1
y Daniela High. Piper se inicia en modo de IPA ya adaptado
mientras otro objeto conserva el único ciclo de eSpeak. Ese
dueño convierte «Sí.» con todos sus terminadores de cláusula,
y también sintetiza la frase con eSpeak. El trabajador de
Piper consume el IPA y entrega PCM en su anillo habitual.

Aprobaron 15 pruebas focales de Piper. El dueño de eSpeak
produjo 5.742 muestras no nulas. Las síntesis de Daniela con
IPA externo y desde texto produjeron 8.448 muestras cada una
a 22.050 Hz. Con los dos ruidos en cero, ambos PCM fueron
idénticos por bits. Este control usa una sola frase corta
y dos procesos, porque eSpeak reclama el ciclo una sola vez
por proceso.

El prototipo acepta IPA que el llamador ya adaptó. El frente
asíncrono actual de eSpeak devuelve separadores de palabra y
pierde los terminadores de cláusula que Daniela necesita.
Queda conectar una solicitud que conserve los terminadores,
despierte al consumidor al completar o fallar y verifique las
generaciones de voz y audio. Para el modo mixto, el origen del
motor también deberá identificar las órdenes que llegan al
lector. f12.037 sigue parcial.

Para reproducir en una copia privada, aplicar
el parche y reemplazar el fixture
`crates/infraestructura_voz/tests/piper_motor_real.rs` por
[el fixture de la sonda](piper_motor_real.rs). Ejecutar la
prueba `ipa_externo_reutiliza_el_dueño_de_espeak_y_conserva_el_pcm`
una vez con `BLINDTEXT_IPA_EXTERNO=1` y otra con esa variable
ausente. Proveer las rutas del modelo con ruido cero y
`BLINDTEXT_PCM_PRUEBA` distinta en cada ejecución. Comparar
ambos archivos con `cmp`.

Huella PCM de ambos procesos
`92ec3b960a4e6fdf0f3e59e0bdceb61030c3ce3ce6157736f4285e5be27f4354`.
Los PCM locales y registros quedaron en
`/home/blindtext/blindtext-1127-ipa.9U1wLl5y`, con target limpio.
