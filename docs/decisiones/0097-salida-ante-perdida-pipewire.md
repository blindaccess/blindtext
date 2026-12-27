# 0097. Cierre del lector al perder la conexión de audio

Al detener el servidor PipeWire de una sesión privada de Debian, el lector
seguía vivo tres segundos después y había dejado de entregar audio. La
unidad de usuario solo puede reiniciarlo cuando el proceso termina.

El lector revisa el estado del flujo en su lazo existente. Si el proveedor
publica un fallo, se conserva su causa. Si un flujo que llegó a estar
conectado aparece cerrado, se informa que la salida dejó de estar
disponible. Un flujo pausado sigue siendo válido y el estado inicial se
distingue de una pérdida posterior.

El error pasa por el cierre ordinario del lector. La unidad existente
puede iniciar una instancia nueva. Una señal de terminación o una salida
solicitada conserva el cierre exitoso, incluso si el flujo ya se perdió.
La revisión usa el tope de espera vigente y la lectura atómica del estado.

Un cambio futuro que conecte el dueño recuperable al lector completo
podrá reemplazar la salida con error por una reconexión dentro del mismo
proceso. Para revertir este cambio se retira la comprobación del flujo
del lazo y se conserva la política de la unidad de usuario.

Desde el 2026-12-25, la decisión
[0132](0132-which-pipewire-the-reader-accepts.md) dice qué versiones acepta el
lector y cuándo usa la placa en forma directa al arrancar. Una pérdida
posterior sigue como se describe acá.
