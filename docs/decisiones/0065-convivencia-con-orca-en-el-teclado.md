# 0065: cuando otro lector tiene el monitor de teclado, blindtext cede y avisa

El instalador actual deja activa la clave de accesibilidad del lector. El aviso
indica cuándo recupera el teclado sin indicar el atajo que baja esa clave.
[Decisión 0092](0092-accesibilidad-de-gnome-en-la-cuenta.md).

## contexto

El monitor de teclado es un nombre del bus de sesión, `org.gnome.Orca.KeyboardMonitor`, que se
reclama entero: el segundo que lo pide recibe `RequestName` con respuesta «existe» y se queda sin
teclado. Orca 51 lo reclama al arrancar, y su servicio de sesión es `org.gnome.Orca1.Service`; en
Orca 48 puede no existir el servicio, pero el nombre del monitor es el mismo.

Hasta hoy, si Orca estaba corriendo, blindtext arrancaba sin teclado, sin decirlo, y los dos leían
el foco: el usuario oía todo dos veces. Es lo primero que le va a pasar al usuario al instalar en su
PC viniendo de Orca.

## decisión

- Al arrancar, si el monitor tiene dueño, blindtext **no pelea**: no intenta reclamarlo.
- En vez del saludo dice un aviso corto, en `mensajes::lector::ORCA_OCUPA_EL_TECLADO`: que Orca está
  activo, que se apaga con Super+Alt+S, que blindtext toma el teclado solo y que mientras tanto queda
  en silencio. Desde la reapertura ya no hace falta reiniciar nada, y el texto lo dice.
- Después del aviso, la voz queda silenciada (`SalidaVoz::silenciar`): no encola nada más, ni focos
  ni ventanas ni eco. Callarse es deliberado: mientras Orca habla, el usuario ya está oyendo todo;
  decir el foco otra vez sería un eco inútil que además tapa a Orca.
- La decisión vive en `dominio::RespuestaAlTeclado` (`ante`, `toma_el_teclado`,
  `avisa_por_el_teclado`, `habla_el_foco`), con pruebas propias, y el montaje la aplica al error
  `ErrorMonitorTeclado::Ocupado`.
- Silicona del resto: si el monitor falla por otra causa, se sigue como antes (sin teclado y con el
  saludo normal).

## la reapertura y la convivencia completa

- Un vigía propio se conecta al bus de sesión con la conexión de `infraestructura_dbus`, manda
  `Hello` y se suscribe a `NameOwnerChanged`, y avisa tres hechos: el monitor de teclado quedó
  libre, el servicio de Orca apareció y el servicio de Orca se fue. Sin sondear: la señal llega por
  el lazo de la conexión a un anillo fijo.
- El `Hello` antes del `AddMatch` es obligatorio: sin él el bus rechaza la regla con
  `AccessDenied` y no manda nada, y si el cliente no mira la respuesta parece que la regla quedó
  puesta. Está medido en `docs/mediciones/2026-11-21-senales-bus-sesion.md`, con la prueba que
  reproduce el camino del lector.
- `dominio::EstadoTeclado` decide: si Orca aparece mientras blindtext tiene el monitor, se cede (se
  suelta el cliente de entrada, que cierra la conexión y libera el nombre, se avisa y se calla); si
  el monitor queda libre y no hay Orca en el bus, se vuelve a pedir y se saluda con «Lector
  activo.»; si Orca se va, se vuelve a pedir.
- Red de seguridad: mientras el lector no tenga el teclado y no haya Orca en el bus, cada 30 s
  vuelve a pedir el monitor. El aviso del bus es el camino principal e instantáneo; el reintento
  cubre que esa conexión se caiga sin que el lector se entere, y no sondea el bus: es un
  `RequestName` que falla en el acto mientras el nombre tenga dueño.
- La reapertura arma piezas nuevas **fuera del camino rápido**: un anillo de teclas y unas marcas
  nuevas para el hilo de entrada. El anillo de teclas del lazo se reemplaza por el de la entrada
  nueva (`Origen::reemplazar_teclas`), con el mismo generador de causas, así que las causas siguen
  sin repetirse. Las marcas de la entrada reabierta no se informan: son de diagnóstico.
- Al arrancar se pregunta una vez, por la misma conexión, si el servicio de Orca está en el bus,
  para distinguir «el monitor lo tiene Orca» de «lo tiene otro lector».

## la prueba real en la vm

`scripts/pruebas-convivencia.sh` corre en una sesión aislada (bus de sesión propio, PipeWire con
sumidero nulo y gnome-shell headless) y tiene dos escenarios:

- `suelta`: `scripts/tenedor-nombre.py` reclama `org.gnome.Orca.KeyboardMonitor` como Orca
  (`RequestName` sin cola) y a los 11 s, con el aviso ya dicho, se lo mata. Blindtext arranca en silencio sin pelear; al
  soltarse el nombre, el dueño pasa a la conexión del lector y el audio del sumidero tiene el aviso
  y «Lector activo.».
- `orca-aparece`: blindtext tiene el monitor y aparece un proceso con `org.gnome.Orca1.Service`;
  blindtext cede, el nombre queda libre y el lector sigue vivo.

Resultados: ocho corridas seguidas de `suelta` de la versión final terminaron con el monitor en
manos del lector, y `orca-aparece` deja el nombre libre con el lector vivo. En el audio de una
corrida buena, con `scripts/correlar-frase.py` y plantillas de `espeak-ng` es-419: «Orca está activo
y tiene el teclado.» correlación 0,60 a los 0,28 s (el aviso completo puntúa menos porque el lector
lo dice por segmentos: 0,22) y «Lector activo.» 0,70 a los 5,27 s, después de soltarse el nombre.
La punta a punta estricta sigue pasando con Insert (17 frases) y con Bloq Mayús (19 frases).

## pruebas

- `dominio`: la respuesta al monitor ocupado y las transiciones de `EstadoTeclado` (cede al
  aparecer Orca, no reclama con Orca en el bus, reabre cuando queda libre sin Orca y cuando Orca se
  va). `infraestructura_wayland`: la interpretación de los cambios de dueño.
- `infraestructura_dbus`: contra un bus privado, el lazo entrega el alta y la baja de un nombre
  reclamado por otro cliente (camino del lector: `Hello` y `AddMatch` por el lazo), y sin `Hello`
  el bus rechaza el `AddMatch` con `AccessDenied`.
- En la vm, con una sesión aislada (pipewire con sumidero nulo y gnome-shell headless): un tenedor
  reclama `org.gnome.Orca.KeyboardMonitor` y después lo suelta; blindtext arranca en silencio, y al
  soltarse el nombre lo toma (el dueño pasa del tenedor a la conexión del lector). En el audio
  grabado del sumidero están las dos frases: el aviso (correlación 0,84) y «Lector activo.»
  (correlación 0,97).
- Al revés: blindtext tiene el monitor y aparece un proceso con `org.gnome.Orca1.Service`;
  blindtext cede y el nombre queda libre.
- La punta a punta estricta sigue pasando con Insert y con Bloq Mayús.

## consecuencias

- El usuario que viene de Orca no oye las dos voces a la vez y sabe qué hacer para pasar a
  blindtext, y no tiene que reiniciar nada: al apagar Orca con Super+Alt+S, blindtext toma el
  teclado solo.
- El aviso y el silencio se aplican también al arranque manual, no solo al servicio.
- Qué se pierde: sin bus de sesión no hay convivencia y todo queda como antes. Ya no se depende de
  `gdbus` ni de `libglib2.0-bin`: el vigía usa la conexión propia.
- El vigía se arma apenas arranca el proceso, antes del montaje de audio y voz: armado después, el
  `AddMatch` podía caer después del aviso y el lector se enteraba tarde o nunca. Era esa demora, y
  no un defecto de `gdbus`, la causa de las corridas que fallaban de vez en cuando; está medido en
  `docs/mediciones/2026-11-21-senales-bus-sesion.md`.
