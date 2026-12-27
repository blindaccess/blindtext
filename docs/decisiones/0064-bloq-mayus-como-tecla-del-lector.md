# 0064: Bloq Mayús como tecla del lector, elegible por preferencia

Escala: f08.013, sobre `dominio::preferencias`, `infraestructura_configuracion`, `mensajes::configuracion`, `infraestructura_wayland::modificadores` y `arranque` (`lector/entrada.rs`, `lector/lazo/atajos.rs`). Nivel 2 del estándar: funcionalidad que respeta las capas del recorrido.

## Problema

El lector solo reconocía Insert como tecla del lector (decir todo, dónde estoy y salir con Insert más una tecla). Un portátil casi nunca tiene Insert a mano, y el usuario quiere usar Bloq Mayús, como la distribución «portátil» de Orca.

## Evidencia

- `modificadores::preparar_modificadores_lector` ya sabía armar Insert (`Escritorio`) o Bloq Mayús (`Portatil`) bajo el mismo bit virtual (`MASCARA_LECTOR`), y el monitor captura los modificadores con `SetKeyGrabs` sobre `org.gnome.Orca.KeyboardMonitor`. Lo único que faltaba era elegir el perfil: el lector real fijaba `Escritorio` en dos lugares (las capturas del hilo de entrada y el seguimiento del lazo).
- Orca separa las dos teclas por distribución: «escritorio» acepta Insert y el Insert del teclado numérico, «portátil» acepta Bloq Mayús. No las junta.
- Capturar Bloq Mayús le quita su función normal a quien escribe en mayúsculas. Si fuera obligatorio para todos, un usuario de escritorio perdería una tecla que usa. Insert, en cambio, casi nadie lo usa.
- GNOME 48.7 resuelve el doble toque del modificador dentro de mutter (`MetaSeatImpl`), no en el monitor. Las decisiones f08.014 y f08.015 lo midieron con teclado real de la sesión: con Bloq Mayús capturado, un toque simple o lento deja las minúsculas y un segundo toque rápido deja pasar la tecla y activa las mayúsculas. El lector no agrega ningún temporizador.

## Decisión

### Es una preferencia, no un par fijo

Clave nueva `tecla-lector` del archivo de preferencias (decisión 0062), con tres valores:

- `insert`: solo Insert. Es el valor por omisión, así que nadie que ya usa el lector nota un cambio.
- `bloqueo-mayusculas`: solo Bloq Mayús, la distribución de portátil.
- `ambas`: las dos teclas, con el mismo efecto y el mismo bit virtual. Para quien alterna entre un portátil y un teclado completo con el mismo archivo.

No se juntan por omisión, como hace Orca con su perfil de escritorio, porque capturar Bloq Mayús tiene costo para quien no lo quiere. No hay opción de la línea de comandos: es una preferencia de uso y se cambia con `blindtext config poner tecla-lector bloqueo-mayusculas` y reiniciando el servicio, como las demás.

### Tipos y capas

- `dominio::TeclaLector` (`Insert`, `BloqueoMayusculas`, `Ambas`), con `ClavePreferencia::TeclaLector` y `ValorPreferencia::TeclaLector`. Solo existen valores válidos.
- `infraestructura_configuracion::formato` lleva los nombres del archivo (`insert`, `bloqueo-mayusculas`, `ambas`). El texto de `config lista` está en `mensajes::configuracion`.
- `PerfilTeclado` gana `Ambos`. La correspondencia `TeclaLector` a `PerfilTeclado` vive en `arranque` (`lector/entrada.rs::perfil_de`) y la usan las dos piezas que tienen que coincidir: las capturas del monitor (`arrancar`) y el seguimiento del lazo (`Lazo::con_tecla_lector`). Si no coincidieran, el monitor capturaría una tecla y el lazo seguiría otra.
- `ConfiguracionLector::tecla_lector` sale solo del archivo. `diagnostico hablar-foco` no lee el archivo, así que sigue con Insert.

### Un toque simple

Bloq Mayús apretada y soltada sola, sin otra tecla en el medio:

- No queda como modificador trabado. El seguimiento libera por el código físico de la tecla en el release, y la máscara vuelve a cero (prueba `un_toque_simple_no_deja_el_modificador_trabado`).
- No dispara ningún comando, no corta la voz (los modificadores sueltos no cortan, ver `PoliticaCorteTeclado`) y no hace eco.
- No cambia el estado de las mayúsculas: con la tecla capturada, mutter se queda con el toque simple. Lo midió f08.014 y se repite en la VM con el lector real (ver Pruebas).
- El doble toque rápido sigue siendo de mutter: deja pasar la tecla y alterna las mayúsculas, como en Orca. Es la forma de escribir en mayúsculas con esta distribución. El lector no lo interpone ni lo imita (decisión de f08.014).

Se eligió que el toque simple no haga nada, en lugar de que alterne las mayúsculas, porque quien usa Bloq Mayús como tecla del lector la aprieta cientos de veces por sesión y un toque que cambiara las mayúsculas arruinaría lo que escribe. Es también el comportamiento de Orca.

## Descartado

- Juntar Insert y Bloq Mayús por omisión: le saca Bloq Mayús a quien no lo pidió.
- Elegir el perfil detectando el teclado (portátil o escritorio): no hay forma confiable de saberlo desde el bus de accesibilidad, y `PerfilTeclado::Desconocido` ya existe justamente para no adivinar.
- Opción de línea de comandos: la tecla del lector no es una perilla de medición, es una preferencia, y el servicio `systemd --user` no debe cambiar de comportamiento por la línea de `ExecStart`.
- Sumar el Insert del teclado numérico a `ambas`: es f08.016 y sigue abierto.

## Límites

- Las dos teclas del lector se capturan siempre que estén elegidas; el cambio se toma al reiniciar el servicio.
- Si Bloq Mayús estaba activa antes de arrancar el lector, sigue activa: el lector no la restaura (lo mismo vale para Orca).
- Solo está probado en GNOME 48.7; KWin comparte el comportamiento del toque simple según f08.015, sin prueba con el lector real.

## Pruebas

- Unitarias: `bloq_mayus_dispara_los_mismos_atajos_que_insert`, `cada_perfil_ignora_la_tecla_del_otro`, `ambas_acepta_las_dos_teclas`, `un_toque_simple_no_deja_el_modificador_trabado` y `cada_tecla_del_lector_tiene_su_perfil` (en `lector/lazo/atajos.rs`), `perfil_ambos_captura_bloq_mayus_e_insert_bajo_el_mismo_bit` (`modificadores.rs`), las de lectura y formato de `infraestructura_configuracion` y `la_tecla_del_lector_sale_solo_del_archivo` (`orden.rs`).
- Punta a punta en la VM: `scripts/pruebas-extremo-a-extremo.sh --tecla-lector caps` pone la preferencia con `blindtext config poner`, arranca el lector real en GNOME headless, manda Bloq Mayús más flecha abajo, Tab y Q con el teclado virtual de mutter, un toque simple y una letra, y compara lo dicho con `docs/pruebas/extremo-a-extremo-lector-caps.esperado`.

## Revertir

Quitar `TeclaLector` de las preferencias y volver a pasar `PerfilTeclado::Escritorio` en `entrada.rs` y `lazo/atajos.rs`. `PerfilTeclado::Ambos` puede quedar: no lo usa nadie más.
