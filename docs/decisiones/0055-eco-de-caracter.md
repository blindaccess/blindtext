# 0055: el eco de carácter se confirma con el texto insertado y nunca toca las contraseñas

Escala: f08.052, sobre `diagnostico hablar-foco`. Relacionada con f08.049 (corte por tecla) y la decisión 0054.

Decisión: en un campo editable el lector dice el carácter que el usuario escribe. El modo por omisión es `confirmado`, porque la medición no le encontró costo de latencia frente a `inmediato` y sí lo prefiere en fidelidad.

- Dos modos, elegidos con `--eco inmediato|confirmado|no`; el valor por omisión es `confirmado`.
- `inmediato` dice el carácter apenas el hilo de entrada entrega la tecla con corte; el carácter sale de la tecla (`unichar` del evento), no del texto del espejo.
- `confirmado` espera el evento `object:text-changed:insert` del objeto enfocado. Ese evento no trae el texto insertado: trae desplazamiento y longitud. Por eso los caracteres escritos esperan en una matriz preasignada de 32 ranuras y cada evento de inserción confirma al más viejo, en orden. Un evento de inserción sin tecla previa no dice nada y se cuenta en `ecos_sin_tecla`.
- Los dos modos son exclusivos: un carácter nunca se dice dos veces. `no` deja el eco apagado.
- El eco solo existe en objetos de texto editables del espejo (`Texto`, `CampoDeTexto` o `DocumentoDeTexto` con el estado `Editable`). Nunca en un campo de contraseña: el rol `password text` del espejo es `CampoDeContrasena` y el espejo no expone otro estado ni atributo que marque un secreto, así que ese rol es la guarda. En un campo de contraseña no se dice el carácter, no se cuentan las teclas (el número revelaría la longitud) y los eventos de inserción se ignoran sin contarse; si hubo teclas en una contraseña, la corrida lo marca una sola vez en `ecos_en_contrasena`.
- El eco corta lo que se estaba diciendo como cualquier tecla, porque el corte de f08.049 ya ocurrió en el hilo de entrada antes de publicar la tecla. La orden de voz del eco usa la prioridad de interrupción de siempre.
- El camino no reserva memoria: el carácter se codifica en un búfer fijo de 4 bytes y la espera de confirmación es la matriz de 32 ranuras, que descarta al más viejo y lo cuenta en `ecos_descartados`.
- Para que `inmediato` sea inmediato, el lazo tiene que enterarse de la tecla en el acto. El servicio de entrada despertaba solo su descriptor de `epoll`, que el lazo no mira: duerme con `park_timeout`. Se agregó `ClienteEntrada::registrar_consumidor(Thread)`: el lazo registra su hilo y cada trama publicada lo despierta además del descriptor. Es aditivo, no cambia lo que ve quien ya leía el descriptor, y tiene prueba propia.
- Marcas propias de la causa del eco, después de las del corte: `tecla_llegada` (111, la escribe el hilo de entrada), `texto_insertado` (112, solo en confirmado), `orden_a_voz_eco` (113) y `primer_cuadro_audible_eco` (114, la escribe el callback). `diagnostico latencia` las resume en su propia sección `eco`, con el total de tecla a primer cuadro audible.

Medición: tres series por modo, alternadas, con la aplicación GTK4 enfocada en su entrada y el teclado virtual de Mutter tecleando 24 letras a 12 por segundo (`scripts/pruebas-eco.sh`, `docs/mediciones/2026-11-17-eco-caracter.md`). Los dos modos dieron un p50 de unos 15 ms y un p95 de unos 25 ms, sin ningún eco posterior a la tecla siguiente. La diferencia de p50 (0,4 ms a favor de `inmediato`) está dentro del ruido y no compensa: en `inmediato` un atajo como Control+S diría una letra que la aplicación no insertó.

Consecuencias: el eco se comporta como el de Orca en campos de texto y no dice nada en contraseñas ni en lo que no se insertó. La medición y los contadores (`ecos_dichos`, `ecos_en_contrasena`, `ecos_sin_tecla`, `ecos_descartados`) dicen qué pasó en cada corrida.

Revertir: volver a `--eco no` por omisión (o quitar la opción), quitar la sección `eco` de `diagnostico latencia` y el registro del consumidor en el cliente de entrada; el corte por tecla de f08.049 no depende de nada de esto.

Desde el 2026-12-25 hace eco cualquier objeto editable que no sea una contraseña ni una terminal: la
[decision 0133](0133-what-the-strict-audit-changed.md)
dice por qué.
