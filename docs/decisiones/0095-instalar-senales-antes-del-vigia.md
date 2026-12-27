# 0095: bloquear las señales de cierre antes de crear el vigía

El lector creaba el vigía de Orca antes de instalar la guardia de señales.
El vigía heredaba una máscara que permitía SIGTERM. En el banco de Debian,
enviarle SIGTERM al proceso dio código 143 y omitió el cierre que vuelca
la bitácora de voz.

El hilo principal instala la guardia antes de crear el vigía y conserva
la suscripción temprana a Orca. Los hilos que se crean después heredan la
máscara. El lazo consume la señal, cierra sus recursos y restaura la
máscara cuando ya terminó la salida.
