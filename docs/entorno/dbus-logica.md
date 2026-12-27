# validación del cable d-bus

estado a la versión `1.00.53`. el cable vive en `crates/infrastructure_dbus`; los sockets, `SCM_RIGHTS` y `poll` en `crates/ffi_linux`.

## qué se valida y dónde

- lógica pura, en la mac y en linux: firma, lector, escritor, encabezado, direcciones, recepción incremental, solicitudes del bus, decodificadores de respuesta, `NameOwnerChanged` y propiedades. son pruebas unitarias dentro de cada módulo y las pruebas de `tests/`: ida y vuelta con `proptest`, mensajes armados a mano, robustez ante bytes al azar y no reservas.
- solo linux, en la vm 201: conexión unix, autenticación sobre el socket, lectura con descriptores y `tests/real_bus.rs`. en la mac esa prueba queda como ignorada con motivo explícito.
- el cierre completo es `scripts/vm.sh verificar`: formato, clippy, pruebas, audit y deny, con prioridad baja. en `1.00.53` dio 5 de 5 pasos y 465 pruebas.

## recepción

- el socket escribe directo en la cola libre de `Recepcion` con `espacio_libre()` y `confirmar(n)`: nunca se lee más de lo que cabe, así que un mensaje legal que sigue a otro casi completo no se rechaza.
- consumir un mensaje solo adelanta un cursor. los bytes pendientes se compactan al inicio únicamente cuando falta espacio para completar el encabezado o el mensaje en curso.
- un mensaje tiene que caber en el búfer entero, y nunca pasa de 128 mib.
- `EntradaConexion` usa `recibir_descriptores` en cada lectura y guarda hasta 64 descriptores en una cola fija. cada mensaje reclama los primeros `UNIX_FDS` de su encabezado. descriptores faltantes, sobrantes, sin negociar o sin lugar en la salida son violaciones y cortan la conexión.
- si un emisor manda más descriptores de los que caben, `recibir_descriptores` los cierra, conserva los bytes y marca `descriptores_perdidos`. solo se descarta el mensaje que los traía y el flujo sigue sincronizado.

## direcciones y conexión

- `interpretar_direcciones` recorre una lista separada por `;` y pasa a la siguiente si una falla. el `;` final se acepta, las claves desconocidas se ignoran y `runtime`, `dir` y `tmpdir` se rechazan porque son de servidor.
- la barra invertida no necesita escape. la especificación escribe el conjunto como `[-0-9A-Za-z_/.\*]` y el regex se presta a leerlo sin ella; `dbus-daemon` la imprime tal cual, comprobado en la vm.
- `ConexionUnix::conectar` recibe un plazo absoluto. salta las direcciones rotas y reintenta la cola llena del servidor con esperas cortas hasta el plazo.

## bus real

- `tests/real_bus.rs` lanza `dbus-daemon --print-address` y espera la línea de dirección con `poll`, sin mirar el sistema de archivos. usa la dirección real con su `guid`, por ruta y por nombre abstracto, y comprueba que un `guid` ajeno se rechaza.
- cubre `Hello`, `AddMatch`, `RemoveMatch`, `RequestName`, `ReleaseName`, `GetNameOwner`, `NameHasOwner`, `NameOwnerChanged`, `Properties.Get`, `GetAll` y `Set` contra el bus y contra un servicio gio. además pasa un descriptor real, un caño, de una conexión a otra por el bus.
- necesita `dbus-daemon` y, para el servicio de propiedades, `python3` con `gi`. si falta algo falla con el motivo; no se salta en silencio.

## no reservas

- `tests/without_reservations.rs` usa `AsignadorContador` de `ffi_linux`, con el `unsafe` aislado allí. mide cero reservas al decodificar eventos y respuestas, recibir fragmentos, saltar valores, escribir mensajes, rechazar mensajes inválidos, y enviar, esperar y recibir bytes y descriptores por un par de sockets, incluida la lectura de producción.

## lo que falta

- el lazo de producción con pedidos en cadena, plazos y cancelación: `f02.023` a `f02.026`.
- `f02.027` a `f02.031`: ida y vuelta por tipo, fuzzing de 24 horas, comparación contra `zbus`, mensajes grabados de gtk4, firefox y chromium, y pruebas contra `dbus-broker`. las pruebas de propiedades y los mensajes armados a mano que ya existen no cierran esos puntos.
- mediciones y la compuerta de la decisión d03: `f02.032` a `f02.036`.
