# Pérdida de foco bajo una ráfaga de AT-SPI

En Debian se publicaron 100.000 `RowInserted` de una aplicación y una
señal `StateChanged:focused` afirmativa de otra, con el consumidor
detenido. El canal de 4096 ranuras recibió 100.001 mensajes, descartó
95.905 y devolvió 4096 al drenar. El foco quedó entre los descartados.

La [sonda](sonda.py) agrega la prueba a una copia del repositorio.
Desde esa copia, correr `python3 RUTA_A_SONDA` y después
`cargo test -p infraestructura_atspi sonda_cien_mil_eventos_bajos_y_un_foco -- --nocapture`.
La aserción describe la pérdida de la base. El arreglo deberá conservar
el foco y comprobar qué datos del espejo quedan por actualizar.

Una segunda corrida reservó las últimas 128 ranuras para señales de
mayor prioridad. El canal drenó 3969 mensajes, incluido el foco, y
descartó 96.032. Para repetirla, aplicar `reserva-prototipo.py` después
de `sonda.py` en la misma copia y volver a correr el test. El prototipo
cubre la admisión bajo esa ráfaga y todavía carece de invalidación.

f18.059 sigue abierto. El siguiente paso es reservar capacidad para foco
y cambios de ciclo de vida. Los mensajes admitidos deben conservar su
orden de llegada. La pérdida debe invalidar el espejo de la aplicación
emisora antes de presentar un evento posterior. Si el tráfico protegido
excede por sí solo la capacidad finita, el lector necesita declarar la
pérdida y recuperar el estado con información del proveedor.

## Reserva e invalidación en el canal

La prueba nueva pasa por el emisor, el receptor, la tanda y dos
aplicaciones registradas en el espejo. De 100.001 señales, se
descartaron 96.032. La tanda aplicó un aviso de pérdida de A después
de sus filas admitidas y antes de procesar el foco de B. La ficha y el
foco de B quedaron vigentes. La ficha y los metadatos de tabla de A
quedaron pendientes de consulta, con sus identificadores conservados.

Una segunda prueba llena el canal con cambios de ventana y verifica
que el foco todavía entra. Una tercera intercala pérdidas generales
con mensajes admitidos y verifica que se drenan aunque el productor
se cierre.

```sh
cargo test -p infraestructura_atspi --lib contrapresion -- --nocapture
```

Con cuatro ranuras, otra prueba envió 100.000 señales afirmativas de
A seguidas por un foco de B. El canal entregó los cuatro mensajes
admitidos, dos avisos precisos y el rescate de B. Se reemplazaron
99.996 focos mientras el consumidor estaba detenido. Otra prueba
insertó un foco normal más reciente y comprobó que descartó el
candidato anterior antes de presentar la tanda.

La prueba de decodificación de GetState distingue un objeto enfocado
de otro que perdió el foco y rechaza firmas distintas de `au`. La
prueba de tamaño preservó la referencia cuando la señal traía una
propiedad de 5.000 bytes. Falta verificar el anuncio recuperado y
su cancelación con un proveedor real en Debian. f18.059 queda abierto.

En la Mac, `scripts/verificar.sh` aprobó formato, Clippy nativo y
cruzado, compilación de aarch64, arquitectura, audit, deny y
duplicación. Audit y deny usaron copias locales de la base de avisos
RustSec. Pasaron 1.391 pruebas de comportamiento. Se saltearon siete
pruebas y la compuerta de latencia, que requieren Linux.

## Verificación del rescate en Debian

El proveedor privado publicó una señal de foco con una propiedad de
5000 bytes. El lector pidió GetState por D-Bus. En la primera corrida
dijo «Foco recuperado, botón». Con el estado enfocado ausente, quedó
en silencio hasta que llegó otro foco. En la tercera corrida, el
proveedor emitió el foco posterior antes de responder GetState.
Aunque la respuesta aún afirmaba que el candidato tenía foco, el lector
solo dijo «Foco posterior de control, botón».
Señales, respuestas y dichos.

Para repetirlo, compilar el binario `blindtext` en Debian y ejecutar:

```sh
scripts/audio-nulo.sh -- /usr/bin/python3 -B docs/mediciones/2026-11-30-contrapresion-atspi/rescate-foco.py --binario target/debug/blindtext
```

La ráfaga de 100.000 eventos y el banco del lector cubren juntos
la regla de la decisión 0088. f18.059 queda acreditado.
Evidencia Linux.
