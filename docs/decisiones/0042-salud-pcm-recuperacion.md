# 0042: comprobar señal al restablecer la salida de voz

Fecha: 2026-11-15. Ampliación acotada de la guardia de preparación, después de reproducir r18 durante recuperación.

Una preparación sana conserva el diccionario en memoria. La sonda retiró únicamente es_dict de su copia privada: sin recuperación, las frases posteriores mantuvieron señal; tras inyectar ENS_NOT_INITIALIZED, restablecer_salida reabrió ese archivo en hilo_voz, fopen devolvió NULL y el anuncio posterior terminó con154 muestras todas nulas. GDB observó entrada y retorno, y los dos controles distinguieron retirada y recarga. La versión187 protegía solo el inicio.

Restablecer la salida ahora aplica temporalmente los ajustes iniciales, comprueba frecuencia y ejecuta la misma guardia completa c"a" sobre el motor prestado. Descarta ese PCM y exige señal. Solo tras éxito reaplica los ajustes confirmados del usuario, incluido volumen cero. El silencio intencional no se interpreta como dependencia defectuosa. Los ajustes temporales no modifican el cache Rust ni preferencias persistentes.

El fallo de guardia se envuelve como ErrorEspeak::SaludRecuperacion con causa tipada; no se clasifica como solicitud ni permite recuperación recursiva. El trabajador conserva también el error original y deja de admitir anuncios cuando no logra restablecer. No reinicializa otro ciclo ni agrega Initialize/Terminate; el único propietario se cierra al terminar. Si falla cualquier etapa no debe reutilizarse el motor parcial.

Se extrae la recuperación a un módulo pequeño y se reutiliza la sonda, sin duplicar unsafe ni el acumulador. La fase de recuperación se distingue de preparación y anuncios en el shim de pruebas; exige texto exacto a y cuenta su PCM aparte. La guardia no publica anuncios ni muestras a la salida del usuario. El límite equivale a cinco segundos de muestras, no interrumpe una llamada C bloqueada. No acredita audio físico, inteligibilidad, seguridad frente a corrupción arbitraria ni supervisión continua de archivos después de cada comprobación.

Revertir esta ampliación conserva la guardia de inicio pero reabre el éxito silencioso reproducido al recargar. Evidencia y sondas en docs/revisiones/2026-11-15-recuperacion-datos. No se suma punto del plan por esta corrección; f10.001 sigue parcial.
