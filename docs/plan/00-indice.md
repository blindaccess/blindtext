# plan de blindtext

lector de pantalla para linux en rust, pensado para reemplazar a orca, con prioridad absoluta en latencia.

cantidad total de puntos: 1872, en 41 fases. El 2026-11-15 se sumaron 61 por la revisión de latencia, repartidos en 15 fases; el detalle y el motivo están en [latencia.md](latencia.md). Antes eran 1811. el total escrito era1801; el2026-11-03 se sumaron9 por críticas a orca (f20/f22/f27). conciliación2026-11-04: f36.100 ya existía pero no figuraba en la cantidad de su fase; se corrige la suma con ese punto, sin crear una tarea nueva.

cada punto tiene un identificador fijo, por ejemplo `f02.014`. los puntos escritos a mano describen trabajo de diseño e implementación. los de las fases f07, f16, f17, f18, f31, f32 y f33 salieron directamente de las fuentes oficiales: un punto por cada método de at-spi, rol, estado, relación, evento, preferencia y comando de orca. por eso son tantos, y por eso ninguno quedó afuera.

este plan se ajusta con cada medición. si un punto queda sin sentido, se marca como descartado con el motivo, no se borra.

## cómo seguir el avance

el estado actual está en [estado.md](estado.md).

## latencia: lo que manda

El presupuesto por etapa, la ruta crítica y las compuertas están en [latencia.md](latencia.md). Ese documento decide el orden de trabajo:

- Primero una ruta de punta a punta que hable y se mida (f11.028); después se profundiza cada pieza.
- Ninguna afirmación de latencia vale sin marca de tiempo y serie guardada.
- La compuerta de latencia corre en `scripts/verificar.sh` desde f01.031; no espera a f37.
- Ninguna fase cierra con su presupuesto roto, y el hito 1 no se marca sin ganarle a Orca en los tres escenarios base (f11.033).
- Mientras el hito 1 no esté marcado, solo se trabaja en la ruta crítica y en defectos.

## hitos

cada hito deja algo que se puede usar y escuchar.

- hito 1, primer lector, fases f00 a f11: habla el escritorio gnome en wayland con espeak-ng directo y pipewire. ya se puede usar sin orca en aplicaciones gtk simples.
- hito 2, voz neuronal, fases f12 a f15: voz `es_AR-daniela-high` con transmisión por partes, caché, aceleración medida y español correcto.
- hito 3, trabajo general, fases f16 a f20: todos los roles, estados y eventos. edición, dónde estoy, decir todo, revisión plana y tablas.
- hito 4, web, fases f21 a f23: firefox y chromium con modo navegación, navegación estructural y regiones vivas.
- hito 5, programar, fases f24 y f25: vscode y terminales en uso diario. desde acá el propio desarrollo se hace con blindtext.
- hito 6, paridad, fases f26 a f33: toolkits, ofimática, braille, matemática, mouse, preferencias, comandos y funciones de orca.
- hito 7, reemplazo, fases f34 a f40: consola, inicio de sesión, seguridad, rendimiento final, paquetes y retiro de orca.

## orden y dependencias

f00 a f06 son la base. f07 corre en paralelo con lo que sigue. no hace falta terminar f07 para llegar al hito 1.

Las dependencias de la lista dicen qué fase necesita a cuál para **cerrarse**, no el orden de trabajo. El orden lo fija la ruta crítica de [latencia.md](latencia.md): f11.028 (esqueleto andante) y f01.026 a f01.032 (marcas, diagnóstico, banco y compuerta) se hacen antes de terminar f08, f09, f10 y f15. f01 no se cierra primero: se construye junto con la ruta y se completa escenario por escenario. Las mediciones de f37.001 a f37.005 se corren desde que existe el esqueleto.

En cada fase, los puntos agregados después del punto de cierre se hacen antes de cerrarla, aunque su número sea mayor.

## fases

- [f00: entorno y proyecto](f00-entorno-y-proyecto.md): 38 puntos. depende de nada.
- [f01: línea base de medición](f01-linea-base-de-medicion.md): 37 puntos. depende de f00.
- [f02: cable d-bus propio](f02-cable-d-bus-propio.md): 41 puntos. depende de f00.
- [f03: generador de interfaces](f03-generador-de-interfaces.md): 23 puntos. depende de f02.
- [f04: conexión a at-spi](f04-conexion-a-at-spi.md): 31 puntos. depende de f03.
- [f05: dominio y mensajes](f05-dominio-y-mensajes.md): 33 puntos. depende de f00.
- [f06: espejo local del árbol](f06-espejo-local-del-arbol.md): 37 puntos. depende de f04, f05.
- [f07: contrato de at-spi por miembro](f07-contrato-de-at-spi-por-miembro.md): 173 puntos. depende de f06.
- [f08: teclado](f08-teclado.md): 52 puntos. depende de f02, f05.
- [f09: audio](f09-audio.md): 41 puntos. depende de f05.
- [f10: espeak-ng en proceso](f10-espeak-ng-en-proceso.md): 24 puntos. depende de f09.
- [f11: primer lector usable](f11-primer-lector-usable.md): 34 puntos. depende de f04, f05, f06, f08, f09, f10.
- [f12: voz neuronal](f12-voz-neuronal.md): 44 puntos. depende de f10.
- [f13: aceleración por hardware](f13-aceleracion-por-hardware.md): 37 puntos. depende de f12.
- [f14: todos los demás motores](f14-todos-los-demas-motores.md): 21 puntos. depende de f10.
- [f15: texto en español](f15-texto-en-espanol.md): 24 puntos. depende de f05.
- [f16: presentación por rol](f16-presentacion-por-rol.md): 132 puntos. depende de f11.
- [f17: estados y relaciones](f17-estados-y-relaciones.md): 68 puntos. depende de f16.
- [f18: manejo de eventos](f18-manejo-de-eventos.md): 60 puntos. depende de f11.
- [f19: texto y edición](f19-texto-y-edicion.md): 61 puntos. depende de f11.
- [f20: navegación general](f20-navegacion-general.md): 40 puntos. depende de f11, f19.
- [f21: documentos web](f21-documentos-web.md): 47 puntos. depende de f20.
- [f22: chromium y chrome](f22-chromium-y-chrome.md): 22 puntos. depende de f21.
- [f23: firefox y thunderbird](f23-firefox-y-thunderbird.md): 12 puntos. depende de f21.
- [f24: electron y vscode](f24-electron-y-vscode.md): 27 puntos. depende de f22.
- [f25: terminales](f25-terminales.md): 16 puntos. depende de f19.
- [f26: gtk, qt y escritorios](f26-gtk-qt-y-escritorios.md): 27 puntos. depende de f20.
- [f27: ofimática y otras aplicaciones](f27-ofimatica-y-otras-aplicaciones.md): 22 puntos. depende de f26.
- [f28: braille](f28-braille.md): 24 puntos. depende de f20.
- [f29: matemática](f29-matematica.md): 14 puntos. depende de f21.
- [f30: mouse](f30-mouse.md): 16 puntos. depende de f20.
- [f31: preferencias](f31-preferencias.md): 183 puntos. depende de f20.
- [f32: paridad de comandos](f32-paridad-de-comandos.md): 228 puntos. depende de f21, f28, f29, f30.
- [f33: paridad de funciones](f33-paridad-de-funciones.md): 50 puntos. depende de f31, f32.
- [f34: consola de texto](f34-consola-de-texto.md): 18 puntos. depende de f09, f10, f12.
- [f35: sesión y arranque](f35-sesion-y-arranque.md): 27 puntos. depende de f20.
- [f36: aportes upstream](f36-aportes-upstream.md): 16 puntos. depende de f08, f22.
- [f37: rendimiento final](f37-rendimiento-final.md): 25 puntos. depende de f33.
- [f38: seguridad y privacidad](f38-seguridad-y-privacidad.md): 17 puntos. depende de f33.
- [f39: distribución](f39-distribucion.md): 16 puntos. depende de f35, f38.
- [f40: retiro de orca](f40-retiro-de-orca.md): 13 puntos. depende de f37, f38, f39.
