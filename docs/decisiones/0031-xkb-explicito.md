# 0031: mapa XKB explícito y reemplazo por generación

Fecha: 2026-11-13, continuación automática tras renovación confirmada. Funcionalidad de infraestructura, sin alterar el lector cotidiano.

ffi_xkbcommon tiene su biblioteca C, ABI y recursos propios; separarlo de ffi_linux permite compartirlo entre entrada/Wayland sin agregar XKB al helper privilegiado. Soname libxkbcommon.so.0 mediante libloading ya fijado; no nueva dependencia externa. Contexto/mapa/estado por RAII y confinamiento por Rc, sin unsafe Send/Sync. Entrada autocontenida hasta1MiB, sin NUL, rutas predeterminadas ni nombres del ambiente. Preparación/reemplazo son control; errores tipados no inventan mapa ni estado vacío.

La traducción conserva hasta32símbolos, distingue tecla sin símbolos de código ausente y rechaza exceso. Un símbolo usa get_one_sym para capitalización consistente en1.7; con múltiples se conserva el resultado de la biblioteca (la transformación Caps difiere antes de1.9). Carácter directo no es Compose. Offset evdev+8 solo por conversión explícita; no se aplica a un código D-Bus sin conocer su espacio.

NumLock se consulta por nombre, sin asumir Mod2. ABI>=1.10 ofrece get_mask; fallback anterior obtiene máscara efectiva y conserva solo modificadores reales consultados por nombre. Linux1.7 conserva virtual+real al serializar: el caso Mod3 dio0x120 y la regresión exige0x20. Ausente o virtual sin mapeo es desconocido. La ruta moderna se revisó contra ABI pública; la evidencia nativa de esta tanda utiliza1.7.

TraductorDistribucion prepara un candidato completo antes de sustituir mapa/estado/máscaras/token. Token Arc sellado por identidad, no por número; rechaza token de otra instancia aun con número igual, antiguo y contador agotado sin mutación. El token acredita vigencia local, no autenticación del transporte.

Esta API exige mapa y modificadores/grupo aportados explícitamente. KeyEvent D-Bus no entrega esos componentes; wl_keyboard no garantiza modificadores fuera del foco y existen múltiples seats y carreras entre canales. No se implementa descubrimiento/seguimiento global ni se acredita .010/.035/.036 completo. Sonda GNOME privado demuestra solo el contraste que registra, sin instalar configuración ni conservar cambios de sesión.

Fuentes primarias: [estado XKB](https://xkbcommon.org/doc/current/group__state.html), [modificadores](https://xkbcommon.org/doc/current/group__components.html), [FAQ de codificación](https://xkbcommon.org/doc/current/faq.html), [Wayland](https://wayland.freedesktop.org/docs/html/apa.html#protocol-spec-wl_keyboard). Detalle del fallback1.7: [state.c](https://github.com/xkbcommon/libxkbcommon/blob/xkbcommon-1.7.0/src/state.c), [keymap-priv.c](https://github.com/xkbcommon/libxkbcommon/blob/xkbcommon-1.7.0/src/keymap-priv.c).
