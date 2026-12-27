# 0062: archivo de preferencias mínimo y `blindtext config`

Escala: f31.001, f31.005 y el primer tramo de f31.010, sobre `dominio::preferencias`, `infraestructura_configuracion`, `mensajes::configuracion` y `arranque` (`config/`, `orden.rs`, `main.rs`, `lector/gancho.rs`). Nivel 2 del estándar: funcionalidad que respeta las capas del recorrido.

## Problema

El usuario eligió de oído una pausa máxima entre segmentos de 60 ms (decisión 0059) y quiere poder cambiarla sin tocar la línea de comandos del servicio `systemd --user`. Hasta ahora `infraestructura_configuracion` era un esqueleto y la única forma era editar `ExecStart` en la unidad.

## Decisión

### Archivo

1. Un solo archivo toml: `$XDG_CONFIG_HOME/blindtext/config.toml`, o `~/.config/blindtext/config.toml` si la variable falta. Como pide la especificación XDG, una `XDG_CONFIG_HOME` vacía o relativa no cuenta.
2. Claves sueltas en la raíz, sin tablas. Las tablas quedan libres para perfiles (f31.002) y ajustes por aplicación (f31.003).
3. Los nombres de las claves son los de las opciones de la línea de comandos, sin los guiones iniciales: `pausa-maxima-ms`, `eco`, `pausa-final-ms`. Así hay un solo nombre para cada cosa, y el guion se oye como una pausa, mientras que el guion bajo se deletrea. Es también el estilo de las claves de Orca que porta f31.
4. Los nombres de las claves y de los valores (`inmediato`, `confirmado`, `no`) viven en `infraestructura_configuracion::formato`: son identificadores del formato, no textos traducibles. La línea de comandos los toma de ahí (`--eco` usa `eco_por_nombre`).

### Claves de hoy

- `pausa-maxima-ms`, de 10 a 2000, por omisión 60: el pedido del usuario (decisión 0059).
- `eco`, `inmediato`, `confirmado` o `no`, por omisión `confirmado`: cambia lo que el usuario oye al escribir y es una preferencia de uso, no de medición.
- `pausa-final-ms`, de 0 a 2000, por omisión 0: es una pausa que se elige de oído, igual que la máxima, y separa una frase de la siguiente en la cola. Por eso el lector real gana también la opción `--pausa-final-ms`, que antes solo tenía `diagnostico hablar-foco`.

Quedan fuera, solo como opciones de la línea de comandos: `--afinidad`, `--porcion-us`, `--latencia`, `--adelanto` y `--sin-precalentado`. Son perillas de medición de latencia, no se oyen como una preferencia y un valor malo empeora la latencia sin que el usuario sepa por qué. Si alguna se vuelve preferencia, entra con su punto de f31.010.

### Tipos

- En `dominio::preferencias`: `PausaMs<MINIMO, MAXIMO>` con constructor que devuelve `Result` (alias `PausaMaxima` y `PausaFinal`), `ModoEco`, `ClavePreferencia`, `ValorPreferencia` y `Preferencias`, que siempre está completa y válida. Los rangos y los valores por omisión salen de ahí; la línea de comandos usa las mismas constantes.
- `ModoEco` reemplaza a `EcoCaracter` de `arranque`: eran el mismo concepto en dos lugares.

### Lectura y errores

- El lector real (`blindtext` y `blindtext lector`) lee el archivo una vez en `main`, antes de montar la voz y el audio. Nada de esto toca el camino rápido.
- Nada del archivo tumba al lector. Un error de sintaxis deja todas las claves por omisión. Una clave o tabla desconocida se ignora. Un valor inválido deja esa clave por omisión y las demás se usan. Un archivo que no se puede leer cuenta como error. Un archivo que no existe no es un error.
- Cada problema es un `AvisoConfiguracion`. El lector escribe cada aviso en la salida de error, que con el servicio queda en el diario (`journalctl --user -u blindtext`). Como el usuario no ve el diario, el saludo pasa a ser «Lector activo. La configuración tiene errores: revisala con blindtext config ver.» Es una sola frase: no agrega latencia a la primera palabra.
- `diagnostico hablar-foco` no lee el archivo: las mediciones y la prueba de punta a punta tienen que dar lo mismo en cualquier máquina.

### Precedencia

Para cada clave: la opción de la línea de comandos si se pasó, si no el archivo, si no el valor por omisión. Por eso `--eco` dejó de tener un valor por omisión en clap: tiene que poder decir «no se pasó».

### `blindtext config`

- `config ver`: la ruta, si el archivo no existe, cada clave con su valor efectivo y si sale del archivo o es el valor por omisión, y después los avisos. No conoce las opciones con que corre el servicio.
- `config poner CLAVE VALOR`: valida con los mismos tipos y escribe. Si la clave o el valor no sirven, o el archivo tiene un error de sintaxis, no toca nada y sale con código 1.
- `config lista`: cada clave, qué admite y su valor por omisión.
- Los textos están en `mensajes::configuracion`: una frase por línea, sin tablas ni columnas.

### Escritura

`toml_edit` en lugar de `toml`: `toml` reescribe el archivo y pierde los comentarios; `toml_edit` cambia solo el valor de la clave y conserva comentarios, orden, espacios, claves desconocidas y el comentario de la misma línea del valor. `toml_edit` ya estaba en `Cargo.lock` (lo usa `proc-macro-crate`); solo suma `toml_writer`, del mismo autor, para escribir. `serde` y `toml` siguen en el workspace sin usar. Se escribe a `config.toml.nuevo` en la misma carpeta y se renombra encima, para que un corte no deje medio archivo. Un enlace simbólico se sigue hasta su destino.

### Recarga

El lector toma el archivo solo al arrancar. Para usar un cambio hay que reiniciar el servicio: `systemctl --user restart blindtext`, que lo deja hablando en unos 300 ms. `config poner` lo dice después de guardar. La recarga en vivo es f31.006 y no va ahora.

## Descartado

- Leer el archivo en cada frase o vigilarlo con inotify: la recarga en vivo pide sincronizar la configuración con el hilo del núcleo y es f31.006.
- Que `config poner` reinicie el servicio por su cuenta: el usuario puede querer cambiar varias claves antes, y un reinicio que no pidió lo deja sin voz un instante.
- `serde` con `deny_unknown_fields`: una clave desconocida tumbaría todo el archivo en lugar de ignorarse.
- Editar el texto línea por línea: no entiende cadenas de varias líneas ni claves entre comillas.

## Límites

- Si la unidad del servicio pasa opciones en `ExecStart`, mandan sobre el archivo y `config ver` no lo sabe.
- `config ver` y `config poner` no validan el archivo contra el lector en marcha: muestran lo que el lector tomaría al reiniciar.

## Revertir

Quitar la llamada a `config::leer_para_el_lector` en `main.rs` y pasar `Preferencias::default()`: el lector vuelve a los valores por omisión y a la línea de comandos. Para quitarlo del todo: borrar `arranque/src/config/`, la orden `Config`, `mensajes::configuracion`, los módulos de `infraestructura_configuracion` y `toml_edit` del workspace.
