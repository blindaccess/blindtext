# Señales difundidas del bus de sesión por la conexión propia

Fecha: 2026-11-21. Medido en la VM (`blindtext-pruebas`, Debian 13, dbus-daemon 1.16) con pruebas
Rust contra un `dbus-daemon` privado; no depende de GNOME.

## La pregunta

El lector escucha el bus de sesión para enterarse de que otro lector suelta
`org.gnome.Orca.KeyboardMonitor` (f08.002). El primer intento usó la conexión propia de
`infraestructura_dbus` y se anotó que «acepta el `AddMatch` pero no entrega las señales
difundidas»; por eso la convivencia quedó sobre un `gdbus monitor` como proceso aparte. Antes de
reemplazarlo hay que saber si el defecto está en el cable, en el lazo o en la regla.

## Cómo se midió

Pruebas nuevas en `crates/infraestructura_dbus/tests/bus_real.rs`, con un bus privado por corrida,
un cliente para el lazo y un par que reclama y suelta un nombre:

- `el_lazo_entrega_los_cambios_de_propietario_del_bus`: reproduce el camino del lector. Conexión
  recién autenticada, `Hello` y `AddMatch` enviados **por el lazo** (`ClienteLazo`), y el par
  reclamando y soltando `org.blindtext.Convivencia`. Se miran las dos señales en la función de
  señales del lazo.
- `sin_saludar_el_bus_rechaza_el_add_match`: la misma conexión manda `AddMatch` **sin** `Hello`
  antes y se lee la respuesta.
- `las_reglas_de_match_habituales_tambien_entregan`: repite el camino feliz con tres reglas
  distintas (`type='signal',member='NameOwnerChanged'`, `type='signal'` y
  `type='signal',interface='org.freedesktop.DBus'`).

## Resultado

- Sin `Hello` antes, el bus contesta el `AddMatch` con el error
  `org.freedesktop.DBus.Error.AccessDenied` y después no manda ninguna señal. Un cliente que no
  mira la respuesta del pedido ve exactamente lo anotado: «el `AddMatch` fue aceptado y no llega
  nada».
- Con `Hello` antes, el lazo entrega los dos cambios de dueño (el alta y la baja), en su propio
  hilo, en las tres corridas.
- Las tres formas habituales de la regla entregan igual.

## Qué significa

El cable, el emparejamiento por serial y el despacho de señales del lazo estaban bien: el único
requisito es saludar primero. La conexión propia alcanza y el `gdbus monitor` no hacía falta.

## La causa de la «intermitencia» no era el bus

Con la conexión propia, la prueba de convivencia volvió a fallar de vez en cuando: en la corrida
fallida el vigía quedaba armado y ninguna señal de `org.gnome.Orca.KeyboardMonitor` llegaba. Con
una marca de tiempo en el armado y otra en el guion resultó que el lector armaba el vigía **5,03 s**
después de arrancar, es decir unos 30 ms después de que el guion matara al tenedor del nombre: el
`AddMatch` caía después del aviso y el aviso se perdía. Con `gdbus monitor` pasaba lo mismo y se
había atribuido al proceso.

El arreglo es de orden: la convivencia se arma apenas arranca el proceso, antes del montaje de
audio y voz, porque solo depende del bus de sesión. Con eso el vigía queda armado **5 ms** después
del arranque (medido: `arranca=…145.768` y armado en `…145.773`), y ocho corridas seguidas de
`suelta` y una de `orca-aparece` terminaron en verde.

## Prueba real de la convivencia con la conexión propia

`scripts/pruebas-convivencia.sh` en la vm, con la convivencia sobre la conexión propia:

- escenario `suelta`, ocho corridas seguidas: en las ocho el monitor de teclado termina en la
  conexión del lector y el lector sigue vivo;
- escenario `orca-aparece`: el lector cede y el nombre queda libre, con el lector vivo;
- audio del sumidero de una corrida: «Orca está activo y tiene el teclado.» con correlación 0,60 a
  los 0,28 s y «Lector activo.» con 0,70 a los 5,27 s (`scripts/correlar-frase.py`);
- después de las nueve corridas no quedó ningún `gnome-shell`.

## Límites

- Se midió con `dbus-daemon` 1.16 de Debian 13; no se probó con `dbus-broker`, que es el que
  GNOME usa en una sesión real. La suscripción es la de siempre (`Hello` + `AddMatch`), así que
  debería comportarse igual, pero no está medido.
- La prueba no cubre que la conexión se caiga en marcha: si eso pasa, el vigía deja de avisar y lo
  cubre el reintento espaciado del lector (cada 30 s mientras no tenga el teclado).
- El armado temprano se midió en la sesión aislada de la vm, donde el montaje tarda unos 5 s; en
  una máquina real ese tramo es más corto, pero el orden es el mismo y el vigía ya no espera al
  audio.
