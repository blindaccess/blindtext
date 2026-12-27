# 0032: primer PCM y evaluación Sonic

Fecha: 2026-11-13. f10.007 usa una frontera observable: orden de voz→primer PCM no nulo en callback, antes de queue_buffer. No hay sensor físico para afirmar primer audio audible. Medir la síntesis o la aceptación al anillo sería otra métrica; las barreras y la atribución se documentan con los datos en docs/mediciones/2026-11-13-primer-pcm.

## Sonic, f10.009

No es una opción nueva de ConfiguracionEspeak: su presencia depende de cómo se compiló libespeak-ng. En1.52.0, SetSpeed utiliza Sonic desde450 o cuando la voz activa su condición rápida por encima de350; sin soporte de build se aplican los ajustes internos. La ruta genera a velocidad base y posprocesa muestras mediante Sonic.

VM: libespeak-ng1 1.52.0+dfsg-5 enlaza libsonic0 0.2.0-13+b1. Los símbolos importados por sí solos no demuestran una llamada. La prueba existente espeak_real pasó normalmente: misma frase,159808muestras a80 y32302a450, con PCM finito/no nulo. En otra ejecución, GDB detuvo intencionalmente un proceso propio al entrar en sonicWriteShortToStream desde libespeak-ng y el hilo_voz de nuestro adaptador; esa ejecución interrumpida es testigo de ruta, no otro test aprobado.

Decisión: conservar el ajuste validado80..450 y la biblioteca del sistema. Sonic ya puede intervenir en450 en este build; no añadir un flag ficticio ni elevar el rango por esta evaluación. No se midió inteligibilidad, calidad audible, ventaja de latencia o velocidad máxima usable; .008 sigue pendiente. Una cuenta de muestras demuestra duración PCM, no comprensión. No se cambia configuración del lector.

Fuentes primarias fijadas: [SetSpeed1.52.0](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/setlengths.c), [procesamiento PCM1.52.0](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/wavegen.c), [opciones de compilación](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/cmake/config.cmake). No se copia código upstream. Para repetir el testigo, ejecutar la prueba propia espeak_real normalmente; luego en proceso separado usar GDB con breakpoint temporal pendiente en sonicWriteShortToStream, run y bt, terminando ese inferior al salir. Sin sesión de audio ni depurar procesos ajenos.
