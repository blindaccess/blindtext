# 0071: el idioma de la sesión elige la voz y los mensajes, con español de respaldo

## contexto

Pedido 8 de `docs/pruebas/2026-11-21-pedidos-del-usuario.md`: el lector tiene que detectar el
idioma del sistema para elegir la voz por omisión y el idioma de los mensajes, y caer a español sin
fallar cuando no haya mensajes en ese idioma. Hoy el lector habla con eSpeak es-419 y los textos son
solo en español, sin mirar la sesión.

## decisión

- `mensajes::idioma` tiene la detección, pura y con pruebas: `de_valores(lc_all, lc_messages,
  lang)` aplica la precedencia de POSIX —`LC_ALL` manda sobre `LC_MESSAGES`, y este sobre
  `LANG`— y `de_valor` toma la subetiqueta de valores como `es_AR.UTF-8`, `es_ES@euro` o
  `en_US.UTF-8`. `C`, `POSIX`, el vacío y lo que no se conoce no piden idioma; si `LC_ALL` pide
  uno desconocido se sigue buscando en las otras dos antes de caer al respaldo.
- El resultado es el enum `IdiomaSesion` (español o inglés), no un texto suelto; `etiqueta()` da la
  subetiqueta para buscar voz o catálogo. Sin idioma reconocido, o sin catálogo para él —hoy solo
  el español lo tiene—, se usa español: la sesión nunca falla por el idioma.
- El ambiente no se lee en `mensajes`: lo lee `arranque` una sola vez al montar el lector y le pasa
  los valores a `de_valores`, como hace con `XDG_CURRENT_DESKTOP` (decisión 0070). Nada de
  `OnceLock` como estado global (revisión de Claude del 2026-11-23).

## consecuencias

- La detección queda lista y probada para cuando haya una segunda voz y un segundo catálogo. Hoy
  elegir con ella es un no-op: eSpeak usa es-419 y los mensajes son en español, así que el resultado
  de la sesión es el mismo que sin detección.
- Queda pendiente la conexión: `PreparacionEspeak` fija la voz de eSpeak, y las voces Piper de otros
  idiomas todavía no existen en el proyecto. Cuando estén, el lugar para elegirlas es el montaje de
  la voz (`arranque`), leyendo `LC_ALL`, `LC_MESSAGES` y `LANG` una vez y pasándolos a `mensajes::idioma::de_valores`, como el entorno de escritorio.
- Los catálogos por idioma ya tienen su puerto (`CatalogoMensajes::por_idioma`); el español sigue
  siendo el catálogo completo.

## Avance en la rama `ingles`

La consola usa `messages::language::of_values` al arrancar para seleccionar la ayuda en español o inglés. Las variantes regionales comparten catálogo y el español funciona como respaldo.

Los casos de uso de presentación y ayuda de teclado aceptan perfiles explícitos en ambos idiomas. El catálogo de presentación conserva la etiqueta regional y omite los mismos estados internos en ambos idiomas.

El binario lee la configuración regional una vez y la usa para la ayuda y el lector principal. La
sesión inglesa usa eSpeak `en-us` por omisión, con `es-419` de respaldo si la voz inglesa falta.
La recuperación de la salida conserva la voz que se montó. Daniela y el modo mixto conservan el
fonetizador español que necesita Piper. Al faltar RHVoice, se intenta eSpeak en el idioma de la
sesión. El diagnóstico de foco conserva sus frases españolas para sostener los guiones existentes.

El lector aplica este idioma a los avisos de inicio y cierre, los anuncios de foco y ventana, los
roles, estados, posiciones y relaciones, la vista general de GNOME, las tablas, los documentos
cargados y los enlaces. Los nombres y las descripciones siguen viniendo de las aplicaciones.

La misma selección alcanza el eco de caracteres, la edición, la selección y la sangría, los
atributos tipográficos y la salida de `config show`, `config list` y `config set`. Los nombres y
valores de las preferencias se muestran como los admite el archivo. En español se aplica el
léxico de BlindText al texto de las aplicaciones y en inglés se entrega el texto al sintetizador.
