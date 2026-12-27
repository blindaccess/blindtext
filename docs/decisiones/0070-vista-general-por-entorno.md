# 0070: la vista general se nombra según el entorno de escritorio

## contexto

f11.025, pedido 5 del usuario: al abrir la vista general de GNOME, blindtext solo dice «campo de
texto». El foco cae en la búsqueda y su ancestro nuevo es el panel que gnome-shell expone como
`Overview`. `dominio::debe_anunciar_ancestro` ya anuncia paneles con nombre, pero el nombre que
llega es el literal interno de gnome-shell, **en inglés y sin traducir**: en la sesión de prueba el
panel se ve como `Overview` y, con la vista abierta y otras ventanas, aparecen también
`Window group` y `Search`. El shell no los traduce con el idioma del sistema.

## decisión

- Los nombres de las partes del sistema salen del propio entorno cuando el entorno los expone
  traducidos. Solo se reemplaza lo que el shell expone como literal interno sin traducir.
- `mensajes::entorno` tiene la tabla: `Entorno` (`Gnome`, `Mate`, `Kde`, `Otro`), `de_valor` para
  leer `XDG_CURRENT_DESKTOP` (que puede traer varios separados por dos puntos) y `vista_general`,
  que devuelve el texto en español solo para GNOME (`Vista general`) y `None` para el resto, donde
  se deja el nombre que exponga el shell.
- `dominio::es_vista_general` reconoce el caso: rol panel, nombre `Overview` y aplicación
  gnome-shell. Un panel con el mismo nombre en otra aplicación no se toca, para no llenar de ruido.
- El anuncio de ancestros dice solo el nombre y el separador («Vista general.»), sin el rol: «panel»
  es ruido para el usuario.
- El entorno se lee una sola vez, en la composición del lector (`arranque`, al armar el lazo con
  `Lazo::con_entorno`), y el lazo lo pasa a la regla al escribir los ancestros. `mensajes` solo
  tiene la tabla y la función pura `de_valor`: nada de estado global ni de leer el ambiente en el
  crate de textos (revisión de Claude). El camino del foco no vuelve a mirar el ambiente.

## consecuencias

- Con GNOME en español, al abrir la vista general se oye «Vista general.» antes del campo de
  búsqueda.
- En MATE, KDE u otro entorno no se reemplaza nada: se dice el nombre que exponga el shell. Cuando
  se agreguen sus tablas, el lugar es `mensajes::entorno`.
- Queda pendiente la prueba real con la vista general abierta: en la vm headless el lector no dejó
  el registro de lo dicho en las corridas propias (muere por `SIGTERM` sin pasar por el cierre);
  la regla está cubierta por pruebas unitarias y la punta a punta estricta sigue en verde.
