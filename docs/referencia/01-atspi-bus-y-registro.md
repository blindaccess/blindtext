# referencia 01: bus de accesibilidad, registro y caché

fuente: `xml/*.xml` y `bus/at-spi-bus-launcher.c` de at-spi2-core 2.62.0, commit `98a7248`, del 2026-10-23. esta página se generó desde esos archivos; las firmas son las reales.

cómo leer las firmas: son tipos de d-bus. `s` texto, `i` entero con signo, `u` entero sin signo, `b` verdadero o falso, `o` ruta de objeto, `v` variante, `d` número decimal, `a` lista, paréntesis es estructura, `a{ss}` es diccionario. `(so)` es la referencia a un objeto accesible: nombre de bus más ruta.

## por qué hay dos buses

la accesibilidad no viaja por el bus de sesión. corre en un bus aparte porque el protocolo habla mucho y saturaría el bus de sesión. el lector primero toca el bus de sesión para pedir la dirección, y después trabaja en el bus de accesibilidad.

## secuencia de conexión

1. si existe la variable `AT_SPI_BUS_ADDRESS`, usar esa dirección. así lo hace libatspi en `atspi-misc.c`.
2. en sesión, llamar a `org.a11y.Bus`, ruta `/org/a11y/bus`, interfaz `org.a11y.Bus`, método `GetAddress`. devuelve la dirección del bus de accesibilidad y lo levanta si hacía falta.
3. en x11 existe una vía vieja: la propiedad `AT_SPI_BUS` de la ventana raíz. blindtext no la usa salvo en el respaldo x11.
4. conectar al socket, autenticar con `EXTERNAL`, llamar a `Hello`.
5. leer el escritorio: nombre `org.a11y.atspi.Registry`, ruta `/org/a11y/atspi/accessible/root`. sus hijos son las aplicaciones.
6. por cada aplicación pedir `Application.GetApplicationBusAddress`. si devuelve una dirección distinta del bus, abrir conexión directa.
7. llamar a `AddMatch` por cada interfaz de eventos y `RegisterEvent` por cada evento que se quiere. sin `RegisterEvent` los toolkits no emiten.
8. pedir `Cache.GetItems` por aplicación para llenar el espejo local.

## rutas y nombres fijos

- nombre del registro: `org.a11y.atspi.Registry`.
- ruta del registro: `/org/a11y/atspi/registry`.
- ruta raíz de cada aplicación: `/org/a11y/atspi/accessible/root`.
- ruta nula: `/org/a11y/atspi/null`.
- ruta de la caché: `/org/a11y/atspi/cache`.
- ruta del controlador de dispositivos: `/org/a11y/atspi/registry/deviceeventcontroller`.
- ruta de señales del lector: `/org/a11y/atspi/screenreader`, interfaz `org.a11y.atspi.Event.ScreenReader`. libatspi la usa para `screen-reader:region-changed`.

## `org.a11y.Bus` en el bus de sesión

- nombre `org.a11y.Bus`, ruta `/org/a11y/bus`.
- método `GetAddress`, entra nada, sale address: `s`: dirección del bus de accesibilidad.

## `org.a11y.Status` en el bus de sesión

- nombre `org.a11y.Bus`, ruta `/org/a11y/bus`.
- propiedad `IsEnabled`, tipo `b`, lectura y escritura: indica si la accesibilidad está activa. firefox la vigila en vivo; chromium la lee una sola vez al iniciar.
- desde at-spi2-core 2.61.0 el lanzador la pone en verdadero solo cuando un lector registra eventos, sin depender de gsettings. en versiones más viejas hay que escribirla o activar `org.gnome.desktop.interface toolkit-accessibility`.
- qt todavía pregunta también por `ScreenReaderEnabled`, que ya no aparece en la introspección de `at-spi-bus-launcher.c`.

## variables de entorno de at-spi

- `AT_SPI_BUS_ADDRESS`: fuerza la dirección del bus.
- `ATSPI_DISABLE_P2P`: con un número mayor a cero apaga las conexiones directas, tanto en libatspi como en atk-adaptor. sirve para pruebas comparativas.
- `ATSPI_NO_CACHE`: libatspi no llama a `GetItems`.
- `NO_AT_BRIDGE`: apaga atk-bridge en la aplicación, según `atk-adaptor/bridge.c`.

## pedir propiedades dentro del evento

`RegisterEvent` recibe una lista de propiedades. el xml dice que está sin implementar, pero el código tiene la lógica: `registryd/registry.c` las guarda, `atk-adaptor/bridge.c` las lee con `add_property_to_event`, y `atk-adaptor/event.c` las agrega al evento.

formato real, leído en `_atk_bridge_find_property_func`:

- solo sirven propiedades d-bus. el rol no se puede pedir, porque `GetRole` es un método.
- las de `Accessible` van sin prefijo: `Name`, `Description`, `Parent`, `ChildCount`.
- las demás llevan prefijo corto: `action.`, `component.`, `selection.`, `table.`, `text.`, `value.`. por ejemplo `text.CaretOffset`.
- un nombre desconocido deja en gnome-shell el aviso `atk-bridge: Request for unknown property`.

estado medido al 2026-11-02, con `dbus-monitor` en la vm, gnome-shell 48.7:

- los nombres `Name`, `Description` y `Parent` son aceptados: no sale `Request for unknown property`.
- `EventListenerRegistered` llega con firma `ssas` y las propiedades.
- `GetRegisteredEvents` devuelve solo `(ss)`, sin propiedades: `registryd/registry.c`, líneas 1094 a 1108.
- medido 2026-11-02 (at-spi 2.56.2, gnome 48.7 headless, `--reregistrar 8`): volver a llamar `DeregisterEvent` y `RegisterEvent` con la aplicación ya abierta no trajo propiedades: 0 de 1059 eventos (502 antes, 557 después), por ninguna aplicación (:1.0, :1.1, :1.4, :1.5). la hipótesis no se confirma.
- por eso una aplicación que arranca después del lector aprende los eventos sin propiedades, y emite el `a{sv}` vacío. 861 de 861 eventos medidos llegaron vacíos.
- es un defecto de at-spi, y tiene consecuencia directa: el lector arranca primero al iniciar sesión, así que el atajo no sirve hasta resolverlo.
- los eventos `defunct` salen vacíos por diseño.

## conexión directa por aplicación

`GetApplicationBusAddress` devuelve un socket propio de la aplicación, y las consultas evitan el salto por el bus. los eventos siguen llegando por el bus. estado real, leído en cada código fuente:

- atk-adaptor: sí. `bridge.c` abre un `dbus_server_listen` propio. cubre gtk3, chromium, firefox y libreoffice.
- gtk4: no. `gtkatspiroot.c` devuelve la dirección del bus común.
- qt: no. `atspiadaptor.cpp` lo declara en la introspección pero no lo implementa y registra una advertencia.
- el crate `atspi` de rust trae la función `p2p` y confirma que los eventos siguen por el bus.
- medido el 2026-11-02 (vm, gnome-shell 48.7, gtk 3.24.49, at-spi 2.62): gnome-shell, gtk3 y xdg-desktop-portal-gtk ofrecen dirección propia y la conexión directa se abre; gtk4 contesta `UnknownMethod` a `GetApplicationBusAddress` en su raíz. por la directa un viaje de `GetRole` cuesta unos 60 µs menos que por el bus.

## firma vieja de la caché en qt

medido el 2026-11-02: la respuesta de `GetItems` de gnome-shell recién arrancado ocupa de 404724 a 438836 bytes (1332 a 1446 objetos), cerca del tope de 512 kib de la sesión; gtk4 trae solo la raíz y la ventana, y gtk3 el árbol entero. qt devuelve `GetItems` con la firma vieja `a((so)(so)(so)a(so)assusau)`. el resto usa `a((so)(so)(so)iiassusau)`. el lector tiene que aceptar las dos.

## `org.a11y.atspi.Registry`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `RegisterEvent`, entra event: `s`, properties: `as`, app_bus_name: `s`, sale nada: pide eventos al registro; sin esto los toolkits no los emiten. el segundo argumento pide propiedades dentro del evento.
- método `DeregisterEvent`, entra event: `s`, app_bus_name: `s`, sale nada: deja de pedir un evento.
- método `GetRegisteredEvents`, entra nada, sale events: `a(ss)`: lista qué eventos pide cada lector.
- señal `EventListenerRegistered`, lleva bus: `s`, event: `s`, properties: `as`: avisa a las aplicaciones que alguien pidió un evento.
- señal `EventListenerDeregistered`, lleva bus: `s`, event: `s`: avisa que ya nadie pide un evento.

## `org.a11y.atspi.Socket`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `Embed`, entra plug: `(so)`, sale socket: `(so)`: una aplicación se registra en el escritorio accesible.
- método `Embedded`, entra path: `s`, sale nada: avisa que un objeto quedó incrustado.
- método `Unembed`, entra plug: `(so)`, sale nada: una aplicación se retira.
- señal `Available`, lleva socket: `(so)`: avisa que el registro está disponible.

## `org.a11y.atspi.Cache`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz; desde la 2 existe la señal `Ready`.
- método `GetItems`, entra nada, sale nodes: `a((so)(so)(so)iiassusau)`: trae en bloque todos los objetos conocidos de la aplicación; base del espejo local. camino rápido.
- señal `AddAccessible`, lleva nodeAdded: `((so)(so)(so)iiassusau)`: avisa que apareció un objeto; actualiza el espejo.
- señal `RemoveAccessible`, lleva nodeRemoved: `(so)`: avisa que desapareció un objeto; actualiza el espejo.
- señal `Ready`, lleva nada: avisa que ya se puede llamar a `GetItems`; agregada en la versión 2.

## `org.a11y.atspi.DeviceEventController`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `RegisterKeystrokeListener`, entra listener: `o`, keys: `a(iisi)`, mask: `u`, types: `u`, mode: `(bbb)`, sale `b`: solo x11: registra escucha global de teclas; en wayland no funciona.
- método `DeregisterKeystrokeListener`, entra listener: `o`, keys: `a(iisi)`, mask: `u`, type: `u`, sale nada: solo x11: quita la escucha de teclas.
- método `GetKeystrokeListeners`, entra nada, sale `a(souua(iisi)u(bbb))`: solo x11: lista los que escuchan teclas.
- método `GenerateKeyboardEvent`, entra keycode: `i`, keystring: `s`, type: `u`, sale nada: genera una tecla sintética.
- método `GenerateMouseEvent`, entra x: `i`, y: `i`, eventName: `s`, sale nada: genera un evento de mouse sintético.
- método `NotifyListenersSync`, entra event: `(uiuuisb)`, sale `b`: reenvía un evento a los que escuchan y espera respuesta.
- método `NotifyListenersAsync`, entra event: `(uiuuisb)`, sale nada: reenvía un evento sin esperar respuesta.

## `org.a11y.atspi.DeviceEventListener`

- propiedad `version`, tipo `u`, solo lectura: versión de la interfaz.
- método `NotifyEvent`, entra event: `(uiuuisb)`, sale `b`: solo x11: entrega una tecla al lector, que decide si la consume.
- señal `KeystrokeListenerRegistered`, lleva listener: `(souua(iisi)u(bbb))`: avisa que se registró una escucha de teclas.
- señal `KeystrokeListenerDeregistered`, lleva listener: `(souua(iisi)u(bbb))`: avisa que se quitó una escucha de teclas.

