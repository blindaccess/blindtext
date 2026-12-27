# Cola y salida común de eSpeak y Daniela

Sonda sobre `bb860db1` en Debian 13. Un dueño conserva ambos
motores con salida a 22.050 Hz y mantiene una cola de hasta ocho
órdenes con identidad propia. eSpeak convierte el texto en IPA
para las órdenes neuronales y conserva su dueño único. Pasaron
dos pruebas de la cola.

- El prototipo drenó las órdenes 2 y 3 en orden.
- En un productor con callback simulado, quedaron 128 muestras
  de la orden neuronal 4 en el anillo antes del corte. La
  orden 5 pendiente se descartó. El callback retiró el audio
  obsoleto y el primer bloque vigente coincidió por bits con
  el de la orden rápida 6.
- Se cortó la orden neuronal 7 antes de retirar PCM y el
  siguiente inicio perteneció a la orden rápida 8.
- Con un solo flujo PipeWire real se reprodujeron en orden la
  voz rápida 9 y la neuronal 10. El productor y el callback
  registraron 65.374 muestras cada uno. Las dos órdenes
  produjeron señal finita. El grafo negoció 48.000 Hz y el
  monitor guardó 288.768 cuadros estéreo.

SHA-256 del PCM capturado en el monitor
`45b641a1878ded3e478ee02d84a1b9c5ac72d52038e6fc6d927504fdbf24a8c4`.
La captura incluye el silencio anterior y posterior a las
órdenes. El corte se comprobó con callback simulado.

La sonda conserva un solo PCM activo y permite encolar,
reemplazar pendientes e interrumpir. Un fallo del motor
vacía la cola en este prototipo. Para llevarlo al lector
queda aislar los fallos recuperables por ID, adoptar los
cortes externos y conservar los límites del camino rápido.
f12.037 sigue parcial.

Para reproducir, aplicar a una copia de `bb860db1` los
parches de IPA asíncrono,
entrada IPA de Piper
y dueño común. Mover el ejemplo y su carpeta a
`crates/pruebas_extremo_a_extremo/examples`. Incluir
[cortes.rs](cortes.rs) dentro del módulo Linux y llamar
`probar_corte_y_audio` al finalizar el caso inicial.
[El guion](medir.sh) conecta [la salida real](blindtext-dueno-pipewire.rs)
en un sumidero privado. La carpeta de ensayo contiene
`repo`, el módulo y el guion.

Resultados y tramos del monitor.

Copia de la sonda en `/home/blindtext/blindtext-1127-audio-mixto.SkcLKPHP` de la VM, con target limpio.
