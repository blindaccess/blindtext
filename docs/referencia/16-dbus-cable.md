# referencia 16: cable d-bus

fuente: [especificación oficial de d-bus](https://dbus.freedesktop.org/doc/dbus-specification.html), versión 0.43, revisión del 2024-10-29, leída el 2026-11-01. secciones: type system, marshaling, message protocol y authentication protocol. esta página resume lo que usa `crates/infraestructura_dbus`; ante cualquier duda manda la especificación.

## formato de mensaje

- un mensaje es un encabezado más un cuerpo. los dos usan el mismo sistema de tipos y el mismo formato.
- la firma del encabezado es `yyyyuua(yv)`.
- el largo del encabezado tiene que ser múltiplo de 8. si no termina en un borde de 8, lleva hasta 7 bytes de relleno en nul. así el cuerpo empieza siempre en un borde de 8.
- el cuerpo no necesita terminar en un borde de 8.
- la firma del cuerpo viaja en el encabezado. si falta, se asume la firma vacía y el cuerpo tiene que medir 0.
- tope de un mensaje completo, con encabezado, relleno y cuerpo: 2 a la 27, o sea 134217728 bytes, 128 mib. no se envía ni se acepta nada mayor.

## orden de bytes

- el primer byte del mensaje dice el orden: `l`, 108, poco significativo primero; `B`, 66, más significativo primero.
- ese orden vale para el encabezado y para el cuerpo.
- cualquier otro valor es un mensaje inválido.

## alineación por tipo

cada valor va alineado de forma natural. los bordes se cuentan desde el primer byte del mensaje, no desde el inicio del cuerpo ni de la lista.

- `y`, `BYTE`: 1.
- `b`, `BOOLEAN`: 4. ocupa 32 bits y solo valen 0 y 1.
- `n`, `INT16`: 2.
- `q`, `UINT16`: 2.
- `i`, `INT32`: 4.
- `u`, `UINT32`: 4.
- `x`, `INT64`: 8.
- `t`, `UINT64`: 8.
- `d`, `DOUBLE`: 8. ieee 754 de doble precisión.
- `h`, `UNIX_FD`: 4. es un índice dentro de los descriptores que acompañan al mensaje.
- `s`, `STRING`: 4, por el largo.
- `o`, `OBJECT_PATH`: 4, por el largo.
- `g`, `SIGNATURE`: 1, porque el largo es un solo byte.
- `a`, `ARRAY`: 4, por el largo.
- `(`, `STRUCT`: 8, sin importar lo que tenga adentro.
- `{`, `DICT_ENTRY`: 8, igual que la estructura.
- `v`, `VARIANT`: 1, por la firma. el valor de adentro se alinea según su propio tipo.

## relleno

- el relleno va antes del valor, nunca después.
- tiene que ser el mínimo necesario y estar hecho de bytes nul. no puede tener basura ni sobrar.
- en una cadena no hay relleno entre el largo y el texto, ni entre el texto y el nul final. el relleno del valor siguiente empieza después del nul.
- en una lista, el relleno que sigue al largo depende del tipo de elemento, y va aunque la lista esté vacía.
- el largo de la lista no cuenta ese relleno inicial, ni relleno después del último elemento.

## cadenas y parecidos

- `STRING` y `OBJECT_PATH`: un `UINT32` con el largo en bytes, los bytes, y un nul que no cuenta en el largo.
- `SIGNATURE`: igual, pero el largo es un solo byte.
- el texto es utf-8 estricto, sin `U+0000`, sin secuencias largas de más y sin puntos por encima de `U+10FFFF`. los no caracteres están permitidos desde la versión 0.21.
- ruta válida: empieza con `/`, los elementos van separados por una sola barra y solo usan `[A-Za-z0-9_]`. ningún elemento vacío. solo la ruta raíz `/` termina en barra. sin tope de largo.

## contenedores

- lista: `UINT32` con el largo en bytes de los elementos, relleno al borde del elemento, y los elementos en orden. tope del largo: 2 a la 26, o sea 67108864 bytes, 64 mib.
- estructura: se alinea a 8 y los campos van en orden. entre paréntesis en la firma, con al menos un campo.
- entrada de diccionario: igual que la estructura, entre llaves. solo puede ser elemento de una lista, tiene exactamente dos tipos, y el primero tiene que ser básico.
- variante: una `SIGNATURE` con un solo tipo completo, seguida del valor de ese tipo.
- las claves repetidas en un diccionario vuelven corrupto al mensaje, pero la especificación no obliga a rechazarlas, por rendimiento.

## firma y sus topes

- largo máximo: 255 bytes.
- anidación máxima: 32 listas y 32 paréntesis abiertos. eso da 64 en total.
- las variantes no pueden llevar la profundidad total del mensaje por encima de 64, contando los demás contenedores.
- solo se aceptan códigos de tipo, paréntesis y llaves.
- no pueden aparecer en una firma, aunque estén reservados: `r`, `e`, `m`, `*`, `?`, `@`, `&` y `^`. tampoco el 0.
- tipos básicos: `y`, `b`, `n`, `q`, `i`, `u`, `x`, `t`, `d`, `h`, `s`, `o`, `g`.
- no son un tipo completo: `aa`, `(ii`, `ii)`.

decisión de blindtext: `{` cuenta para la profundidad total de 64, junto a listas y estructuras. la especificación habla de contenedores en general, y una entrada de diccionario lo es.

## encabezado fijo

los primeros 16 bytes de todo mensaje:

- byte 0: orden de bytes.
- byte 1: tipo de mensaje.
- byte 2: banderas, un o de bits. las desconocidas se ignoran.
- byte 3: versión mayor del protocolo. hoy es 1. si no coincide hay que cortar la conexión.
- bytes 4 a 7: `UINT32` con el largo del cuerpo.
- bytes 8 a 11: `UINT32` con el serial. nunca es 0.
- bytes 12 a 15: `UINT32` con el largo de la lista de campos.

la lista de campos arranca en el byte 16, que ya es borde de 8.

tipos de mensaje:

- 0, `INVALID`: inválido.
- 1, `METHOD_CALL`: llamada de método.
- 2, `METHOD_RETURN`: respuesta con datos.
- 3, `ERROR`: respuesta de error.
- 4, `SIGNAL`: señal.
- cualquier otro se ignora, pero igual tiene que estar bien formado.

banderas:

- `0x1`, `NO_REPLY_EXPECTED`: no se espera respuesta.
- `0x2`, `NO_AUTO_START`: el bus no levanta al dueño del destino.
- `0x4`, `ALLOW_INTERACTIVE_AUTHORIZATION`: se admite una autorización interactiva.

## campos del encabezado

cada campo es una estructura `(yv)`: código y valor.

- 0, `INVALID`: nunca puede aparecer.
- 1, `PATH`, tipo `o`. obligatorio en `METHOD_CALL` y `SIGNAL`.
- 2, `INTERFACE`, tipo `s`. obligatorio en `SIGNAL`, opcional en `METHOD_CALL`.
- 3, `MEMBER`, tipo `s`. obligatorio en `METHOD_CALL` y `SIGNAL`.
- 4, `ERROR_NAME`, tipo `s`. obligatorio en `ERROR`.
- 5, `REPLY_SERIAL`, tipo `u`. obligatorio en `ERROR` y `METHOD_RETURN`.
- 6, `DESTINATION`, tipo `s`. opcional.
- 7, `SENDER`, tipo `s`. opcional. en un bus lo escribe el bus.
- 8, `SIGNATURE`, tipo `g`. opcional.
- 9, `UNIX_FDS`, tipo `u`. opcional. si falta, no hay descriptores.

reglas:

- un código desconocido se acepta y se ignora, pero tiene que estar bien formado.
- un campo conocido con el tipo equivocado vuelve corrupto al mensaje.
- un campo conocido en un tipo de mensaje que no lo usa se ignora.
- un campo repetido no está regulado por la especificación. decisión de blindtext: se rechaza, para que un filtro y un consumidor no lean valores distintos del mismo mensaje.

## nombres válidos

- interfaces, nombres de bus y miembros: 255 bytes como máximo.
- interfaz: dos o más elementos separados por punto, con `[A-Za-z0-9_]`, sin empezar con dígito.
- nombre de error: mismas reglas que la interfaz.
- miembro: al menos un byte, con `[A-Za-z0-9_]`, sin empezar con dígito y sin puntos.
- nombre de bus: dos o más elementos separados por punto, con `[A-Za-z0-9_-]`. no puede empezar con punto. si empieza con `:` es nombre único de conexión, y sus elementos sí pueden empezar con dígito.

Outgoing messages and incoming socket frames validate names. Raw decoding
keeps the explicit name check for callers inspecting stored data.
Socket validation
checks complete bodies before dispatch and headers before discarding
oversized frames. The rules below describe the lower-level decoder.

## qué se valida al leer y cuándo

- al decodificar el encabezado: los topes de largo, el relleno, el tipo de cada campo, los obligatorios, las rutas y la firma. el cuerpo no se mira.
- al leer un valor: su rango, su relleno y, en una ruta, un booleano o una firma, su regla.
- al pedir el texto de una cadena: el utf-8 y que no tenga un nul adentro. los bytes crudos están disponibles sin validar.
- al saltar un valor: solo lo necesario para no perderse. una lista se cruza por su largo, sin entrar.
- los bytes de más al final del cuerpo solo se detectan al recorrerlo con `Mensaje::valores`.

## autenticación

- antes de los mensajes hay un protocolo de texto, un perfil de sasl. cada línea termina en `\r\n` y todo es ascii.
- justo al conectar, el cliente manda un byte nul. un nul en cualquier otro lado es un error.
- comandos del cliente: `AUTH`, `CANCEL`, `BEGIN`, `DATA`, `ERROR` y `NEGOTIATE_UNIX_FD`.
- comandos del servidor: `REJECTED`, `OK`, `DATA`, `ERROR` y `AGREE_UNIX_FD`.
- el servidor contesta cada línea con una línea, salvo `BEGIN`, que no tiene respuesta.

## mecanismo `EXTERNAL`

- la identidad es el uid en decimal, en ascii, y eso viaja en hexadecimal. el uid 1000 da `AUTH EXTERNAL 31303030`.
- las credenciales reales las da el sistema por el socket.

ejemplo de la especificación:

```
C: AUTH EXTERNAL 31303030
S: OK 1234deadbeef
C: BEGIN
```

## estados del cliente

- esperando `OK`, con `EXTERNAL` y respuesta inicial:
  - `OK`: autenticado. se manda `BEGIN`, o `NEGOTIATE_UNIX_FD` si se quiere negociar.
  - `REJECTED`: se prueba otro mecanismo. si no quedan, se abandona.
  - `DATA` o `ERROR`: se manda `CANCEL` y se pasa a esperar el rechazo.
  - cualquier otra cosa: se manda `ERROR` y se sigue esperando.
- esperando el rechazo:
  - `REJECTED`: se prueba otro mecanismo, o se abandona.
  - cualquier otra cosa: se corta la conexión.
- esperando el acuerdo de descriptores:
  - `AGREE_UNIX_FD`: se activan los descriptores y se manda `BEGIN`.
  - `ERROR`: quedan apagados y se manda `BEGIN`. no es un fallo de autenticación.
  - cualquier otra cosa: se corta la conexión.

después de la línea `\r\n` que precede al `BEGIN`, el byte siguiente que llega ya es del flujo de mensajes.

## `NEGOTIATE_UNIX_FD`

- solo se puede mandar después de `OK`, y solo en transportes que pasan descriptores.
- el servidor contesta `AGREE_UNIX_FD` o `ERROR`.

ejemplos de la especificación:

```
C: AUTH EXTERNAL 31303030
S: OK 1234deadbeef
C: NEGOTIATE_UNIX_FD
S: AGREE_UNIX_FD
C: BEGIN
```

```
C: AUTH EXTERNAL 31303030
S: OK 1234deadbeef
C: NEGOTIATE_UNIX_FD
S: ERROR Not supported on this OS
C: BEGIN
```

## qué hacer con lo inválido

- la especificación pide validar estricto y cortar la conexión de inmediato ante cualquier violación, sin avisar.
- lo que sí es una extensión prevista y no se trata como inválido: comandos desconocidos de autenticación, tipos de mensaje desconocidos y campos desconocidos.

## direcciones

- una dirección es un transporte, dos puntos y pares `clave=valor` separados por comas. varias direcciones se separan con `;`, y el cliente prueba en orden hasta que una conecta. un `;` final se acepta.
- el valor se escapa con `%hh` en hexadecimal de dos cifras. quedan sin escapar los bytes `[-0-9A-Za-z_/.\*]`, o sea letras, dígitos, guion, guion bajo, barra, punto, barra invertida y asterisco. un byte fuera de ese conjunto sin escapar es un error. la barra invertida está en el conjunto aunque el regex de la especificación se preste a leerlo como `\*`: `dbus-daemon` imprime `unix:path=/tmp/a\b` sin escapar, comprobado en la vm el 2026-11-01.
- transporte `unix`: exactamente una de `path`, `abstract`, `runtime`, `dir` o `tmpdir`. un cliente solo puede usar `path` y `abstract`; las otras tres son de servidor.
- `guid` es opcional: 16 bytes en hexadecimal. si está, el servidor tiene que entregar el mismo en su `OK`.
- una clave desconocida se ignora, para convivir con extensiones futuras. su valor igual tiene que estar bien escapado.
- `dbus-daemon --print-address` imprime la dirección real con `guid`, y con `unix:tmpdir` o `unix:dir` el nombre lo elige el servidor, a veces abstracto.
