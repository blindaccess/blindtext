# referencia 11: voz y motores de linux

fuentes leídas el 2026-11-01: `OHF-Voice/piper1-gpl` versión 1.8.0, `libpiper/include/piper.h`, `docs/STREAMING.md`, `docs/VOICES.md`; `espeak-ng/espeak-ng` versión 1.52.0; `brailcom/speechd`, `doc/ssip.texi`; `project-spiel/libspeechprovider`, `interface/org.freedesktop.Speech.Provider.xml`; tarjetas de modelo en hugging face; `supertone-inc/supertonic`; `k2-fsa/sherpa-onnx` versión 2.0.1.

## motores disponibles en linux

- espeak-ng: formantes, liviano, responde al instante y aguanta velocidades muy altas. además es el fonemizador de piper.
- piper: neuronal vits en onnx, en proceso o por libpiper.
- speech dispatcher: servidor que unifica motores por el protocolo ssip. por defecto en orca.
- spiel: bus d-bus de proveedores de voz, con espeak y piper como proveedores. experimental en orca.
- rhvoice: voces por parámetros estadísticos.
- festival y flite: síntesis clásica.
- svox pico: voces compactas.
- mbrola: difonos, se usa a través de espeak-ng.
- kokoro: neuronal de 82 millones de parámetros.
- supertonic: neuronal en onnx, con 31 idiomas.
- matcha, vits y otros: disponibles empaquetados por sherpa-onnx.

la decisión del proyecto es tener todos detrás de un mismo puerto `MotorVoz`, pero con un camino directo en proceso para los de baja latencia.

## espeak-ng

biblioteca `libespeak-ng`, licencia gpl-3.0 o posterior.

api clásica en `speak_lib.h`: `espeak_Initialize`, `espeak_SetSynthCallback`, `espeak_SetUriCallback`, `espeak_SetPhonemeCallback`, `espeak_Synth`, `espeak_Char`, `espeak_Key`, `espeak_SetParameter`, `espeak_GetParameter`, `espeak_SetPunctuationList`, `espeak_SetPhonemeTrace`, `espeak_TextToPhonemes`, `espeak_CompileDictionary`, `espeak_ListVoices`, `espeak_SetVoiceByName`, `espeak_SetVoiceByFile`, `espeak_SetVoiceByProperties`, `espeak_GetCurrentVoice`, `espeak_Cancel`, `espeak_IsPlaying`, `espeak_Synchronize`, `espeak_Terminate`, `espeak_Info`.

api nueva en `espeak_ng.h`: `espeak_ng_Initialize`, `espeak_ng_InitializeOutput`, `espeak_ng_InitializePath`, `espeak_ng_GetSampleRate`, `espeak_ng_SetParameter`, `espeak_ng_SetPhonemeEvents`, `espeak_ng_SetPunctuationList`, `espeak_ng_SetVoiceByName`, `espeak_ng_SetVoiceByFile`, `espeak_ng_SetVoiceByProperties`, `espeak_ng_Synthesize`, `espeak_ng_SynthesizeMark`, `espeak_ng_SpeakKeyName`, `espeak_ng_SpeakCharacter`, `espeak_ng_Cancel`, `espeak_ng_Synchronize`, `espeak_ng_Terminate`, `espeak_ng_SetOutputHooks`, `espeak_ng_SetRandSeed`, compiladores de voces y diccionarios.

En los headers públicos de la versión 1.52.0 figura `espeak_TextToPhonemes`, con entrada terminada en NUL; no figura `espeak_TextToPhonemesWithTerminator`. Ver [header `speak_lib.h` del tag 1.52.0](https://raw.githubusercontent.com/espeak-ng/espeak-ng/1.52.0/src/include/espeak-ng/speak_lib.h).

para blindtext importan dos usos:

- texto a fonemas con `espeak_TextToPhonemes`, como entrada de las voces neuronales.
- voz de respaldo y de alta velocidad.

### Salud operacional del PCM en la preparación

Desde la corrección r18 del 2026-11-15, `PreparacionEspeak::nueva() -> Result<Self, ErrorEspeak>` solo entrega una preparación adoptable después de comprobar señal PCM con la configuración inicial. Tras configurar salida síncrona, voz `es-419`, parámetros y frecuencia, usa el mismo recorrido de síntesis para `c"a"`. Descarta todo ese PCM y exige síntesis `Terminada`, alguna muestra y alguna muestra no nula. El receptor continúa después de encontrar señal positiva para completar el centinela; no lo convierte en una cancelación. No entrega muestras a un dispositivo ni a las colas o receptores del usuario.

La cantidad máxima es `u64::from(frecuencia) × 5`; a 22050 Hz son 110250 muestras. Se acepta el límite exacto, se rechaza por completo el bloque que lo exceda y no se reabre el receptor. Es un límite de muestras acumuladas, no un timeout de C. Un backend bloqueado sin volver al callback no queda interrumpido por esta guardia. La operación sucede antes de crear el trabajador de voz y fuera del camino de tiempo real; C puede reservar memoria.

La guardia recibe el dueño `Estado` y construye un motor temporal con los ajustes iniciales confirmados. Como `MotorEspeak` no implementa `Drop`, en éxito puede devolver `motor.estado` a la preparación sin terminar el motor. Ante error el temporal destruye ese estado una vez y no devuelve una preparación; el ciclo global queda reclamado. El centinela no vuelve a consultar `ListVoices` ni modifica el contrato del snapshot propietario.

La firma de `nueva` permanece igual, con una nueva variante `ErrorEspeak::SaludPreparacion(ErrorSaludPcmEspeak)`:

- `SinMuestras`: la síntesis terminó sin entregar muestras.
- `PcmSilencioso`: entregó muestras, todas iguales a cero.
- `LimiteMuestras { maximo }`: excedió la cantidad admitida.
- `SintesisNoTerminada { resultado }`: no concluyó como `Terminada`.
- `Sintesis { fuente }`: conserva el error del recorrido de síntesis dentro de `Box<ErrorEspeak>`.

Los errores exteriores de la guardia no son de solicitud y no permiten restablecimiento, incluso si su causa original sí tenía esa clasificación durante el uso ordinario. La causa no se inventa como estado C: `source()` expone `ErrorSaludPcmEspeak`; en `Sintesis`, su siguiente fuente tiene tipo concreto `Box<ErrorEspeak>` con operación y estado originales. Esta forma corresponde al derive de `thiserror` 2.0.21. Los consumidores que descomponen exhaustivamente el enum deben considerar la nueva variante.

La autoprueba calienta el sintetizador y añade una llamada de síntesis antes de adoptar. Su PCM no pertenece al primer anuncio y no consume ids, épocas ni avisos. El costo de preparación y las mediciones posteriores de orden→primer PCM se deben interpretar por separado; una primera orden en ese proceso ya usa un backend calentado. Las fixtures y los contadores de llamadas deben distinguir ambas etapas.

La reproducción anterior mostró éxito silencioso con un diccionario ausente: en la [fuente oficial](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/voices.c#L674-L678), `LoadVoice` no comprueba el valor devuelto por [LoadDictionary](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/dictionary.c#L181-L250). La guardia trata el resultado como salud operacional, sin inferir qué archivo está ausente ni sustituirlo por una comprobación de existencia. Mitiga r18 al preparar; los datos modificados después y su recarga durante recuperación siguen fuera de cobertura. No acredita inteligibilidad, pronunciación correcta, sonido audible, contención de fallos arbitrarios de C ni una corrección de doble liberación. La [decisión 0041](../decisiones/0041-salud-pcm-preparacion.md) fija el alcance; no declara cierre total ni integración de la tanda.

### Catálogo propietario de voces durante la preparación

Contrato revisado el 2026-11-14 contra el tag oficial 1.52.0. La operación pública es `PreparacionEspeak::catalogo_voces(&mut self) -> Result<CatalogoVocesEspeak, ErrorCatalogoVoces>`. Solo está disponible antes de adoptar el motor. El préstamo mutable excluye consultas simultáneas mediante la API segura, aunque la preparación pueda compartirse entre hilos. Sigue vigente un único ciclo de inicialización por proceso y la prohibición de otros consumidores directos de la biblioteca.

La primera consulta intenta enumerar y copiar. Al tener éxito conserva un snapshot Rust y las siguientes consultas clonan su `Arc`, sin volver a consultar C. Ante cualquier fallo la tentativa queda consumida: la primera respuesta conserva su error y las siguientes devuelven `ConsultaAnteriorFallida`. No existe actualización del catálogo. Los catálogos entregados sobreviven a `adoptar` y al cierre mediante `espeak_ng_Terminate`; un nuevo ciclo del motor requiere otro proceso. Esta garantía limita las llamadas del nuevo método, no las llamadas internas que eSpeak pueda realizar durante la selección inicial de voz.

El backend devuelve un vector terminado en puntero NULL. Cada `espeak_VOICE` tiene, en orden, tres punteros `const char *` para nombre, idiomas e identificador; cuatro `unsigned char` para género, edad, variante y uso interno; un `int` de puntuación y un `void *` reservado. El binding usa disposición C y declara todos los campos para conservar tamaño, offsets y alineación. Solo copia los metadatos públicos. Con especificación NULL, eSpeak omite variantes y voces MBROLA. Ver [cabecera oficial](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/include/espeak-ng/speak_lib.h#L506-L545).

`languages` no es una cadena C simple: contiene pares de un byte de prioridad no nula y una etiqueta UTF-8 terminada en NUL; un byte de prioridad cero termina la lista. Una prioridad numérica menor indica mayor preferencia. `ReadVoiceFile` agrega las declaraciones de idiomas sin deduplicarlas y `ListVoices` combina los directorios de voces e idiomas sin declarar unicidad de identificadores. Se preservan orden, repeticiones y valores originales; no se impone BCP 47 ni se resuelven las etiquetas como rutas. Ver [lectura de metadatos](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/voices.c#L143-L228) y [enumeración oficial](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/voices.c#L1272-L1339).

Los tipos públicos mantienen el contrato explícito:

- `CatalogoVocesEspeak::voces()` entrega una vista de sus `VozEspeak`, propiedad de Rust.
- Cada voz expone `nombre()`, `identificador()`, `idiomas()`, `genero()` y `edad()`.
- `IdiomaVozEspeak` conserva `etiqueta()` y `PrioridadIdiomaEspeak`; `valor()` devuelve el byte entre 1 y 255.
- `GeneroVozEspeak` distingue `Ninguno`, `Masculino`, `Femenino` y `Desconocido(u8)` para bytes futuros o desconocidos, sin convertirlos a una enumeración C.
- `EdadVozEspeak` distingue `NoEspecificada` para cero y `Anios(NonZeroU8)` para los demás bytes.

La copia tiene estos límites locales, incluidos los terminadores:

- Hasta 350 entradas del vector contando su NULL final; admite como máximo 349 voces.
- Hasta 1024 bytes por nombre e identificador, incluido NUL: 1023 bytes de contenido como máximo.
- Hasta 32 idiomas y 300 bytes totales de lista binaria por voz, incluidos prioridad y terminadores.

Se rechazan punteros nulos, catálogo o listas requeridas vacías, textos vacíos o compuestos solo por espacios, UTF-8 inválido y ausencia de terminadores dentro de los límites. Los textos aceptados se conservan sin recortarlos. `ErrorCatalogoVoces::codigo()` devuelve `Nulo`, `Vacio`, `Limite`, `SinTerminacion`, `Utf8`, `Reserva` o `ConsultaAnteriorFallida`; `CampoCatalogoVoces` identifica el campo técnico. Los fallos de UTF-8 y `try_reserve_exact` conservan su fuente. Los errores no incorporan nombres, etiquetas, rutas ni contenidos de los archivos de voces.

La consulta puede reservar memoria y leer archivos en C; se ejecuta fuera del camino de tiempo real. Las reservas de los vectores Rust son falibles, pero `Arc::new` puede abortar por falta de memoria. No se promete contener falta de memoria interna de C, una ABI incompatible ni punteros hostiles: la lectura acotada depende de que la biblioteca cumpla su contrato de memoria válida. La [implementación oficial](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/voices.c#L1259-L1313) libera las voces al volver a enumerar, y la [terminación](https://github.com/espeak-ng/espeak-ng/blob/1.52.0/src/libespeak-ng/speech.c#L847-L882) también las libera; por eso nunca se conservan punteros C en los objetos públicos.

La [decisión 0039](../decisiones/0039-catalogo-voces.md) fija la copia inicial; la [decisión 0043](../decisiones/0043-consulta-voces-idioma.md) amplía el snapshot con `por_idioma(etiqueta)`. Esta consulta devuelve un iterador prestado de `CoincidenciaIdiomaEspeak`, con `voz()` e `idioma()`; cada entrada coincidente conserva su prioridad. Compara bytes UTF-8 completos y exactos, sin normalizar, recortar ni buscar variantes o prefijos. La etiqueta vacía o ausente produce cero entradas. Conserva orden y duplicados de pares voz/idioma, aun dentro de una voz, sin ordenarlos por prioridad. El iterador presta tanto catálogo como etiqueta durante su uso; puede consultar el snapshot después de adoptar y cerrar el motor. No vuelve a C ni reconstruye el catálogo.

No hay selección por idioma, parámetros nuevos ni integración productiva del catálogo. Consultar no prueba que cada voz tenga datos sanos: las guardias PCM solo cubren la voz que el motor prepara o recupera. F10.001 sigue parcial y este contrato no acredita otro punto completo.

## piper

- licencia del código de piper1-gpl: gpl-3.0.
- trae espeak-ng embebido para fonemas.
- arquitectura: voces vits exportadas a onnx. calidades `x_low` y `low` a 16 khz, `medium` y `high` a 22,05 khz.
- la fundación open home busca mantenedores.

api c en `piper.h`: `piper_create`, `piper_create_with_options`, `piper_free`, `piper_default_synthesize_options`, `piper_synthesize_start`, `piper_synthesize_next`, `piper_version`.

### transmisión por partes: clave para la latencia

por defecto libpiper sintetiza toda la oración antes de devolver audio. `docs/STREAMING.md` dice textual que eso se nota en lectores de pantalla.

la solución es partir la voz en codificador y decodificador con `python3 -m piper.split_voice_for_streaming model.onnx`. eso crea `model.encoder.onnx` y `model.decoder.onnx`. el codificador corre una vez por oración y el decodificador corre por partes:

- el primer trozo es chico para que el primer sonido salga rápido.
- los siguientes se calculan según la velocidad medida del decodificador.
- los trozos se solapan más que el campo receptivo, así el audio queda igual al decodificado de una vez.
- los fonemas y alineaciones salen con el primer trozo.

el script solo necesita el paquete `onnx` de python para partir la voz una vez. blindtext lo hace al instalar la voz, y después no usa python.

### voces en español de piper

en `rhasspy/piper-voices`:

- `es_AR`: `daniela`, calidad alta, 22,05 khz. dataset con licencia cc by-sa 4.0.
- `es_MX`: `ald`, `claude`. `claude` tiene dataset apache-2.0.
- `es_ES`: `carlfm`, `davefx`, `mls_10246`, `mls_9972`, `sharvard`.

`es_AR-daniela-high` es la voz inicial del proyecto por ser rioplatense. cada voz trae su tarjeta de modelo y hay que respetar su licencia.

## kokoro

- 82 millones de parámetros, voces en español: `ef_dora`, `em_alex`, `em_santa`.
- existe una exportación de transmisión a onnx en `msgflux/Kokoro-82M-streaming-onnx`, con recipientes de tamaño fijo. la más chica busca la menor latencia del primer trozo, pensada para palabras sueltas.
- las comparaciones publicadas no coinciden entre sí, así que se mide en el equipo real.

## supertonic

- supertonic 3 salió el 2026-04-29, con 31 idiomas incluido español, y pesos onnx.
- atención: el repositorio original está archivado. el aviso dice que terminó el desarrollo y el soporte. los pesos siguen en `supertone-oss-archive`.
- licencia de los pesos: openrail-m. el código de ejemplo es mit.
- sherpa-onnx lo empaqueta en int8.
- se evalúa como opción, pero no como voz principal por estar sin mantenimiento.

## sherpa-onnx

- versión 2.0.1 del 2026-10-26.
- empaqueta muchos modelos de voz y tiene api c.
- blindtext la usa como referencia y como banco de comparación, no como dependencia del camino rápido.

## speech dispatcher y ssip

protocolo de texto por socket unix. comandos principales de `doc/ssip.texi`:

- salida: `SPEAK`, `CHAR`, `KEY`, `SOUND_ICON`.
- control: `STOP`, `CANCEL`, `PAUSE`, `RESUME`, con `id`, `all` o `self`.
- prioridad: `SET self PRIORITY`.
- bloques: `BLOCK BEGIN`, `BLOCK END`.
- parámetros: `SET self CLIENT_NAME`, `SET ... OUTPUT_MODULE`, `GET OUTPUT_MODULE`, `SET ... LANGUAGE`, `SET self SSML_MODE`, `SET ... PUNCTUATION`, `SET ... SPELLING`, `SET ... CAP_LET_RECOGN`, `SET ... VOICE_TYPE`, `GET VOICE_TYPE`, `SET ... SYNTHESIS_VOICE`, `SET ... RATE`, `GET RATE`, `SET ... PITCH`, `GET PITCH`, `SET ... VOLUME`, `GET VOLUME`, `SET ... PAUSE_CONTEXT`, `SET ... HISTORY`.
- información: `LIST OUTPUT_MODULES`, `LIST VOICES`, `LIST SYNTHESIS_VOICES`.
- eventos: inicio, fin, índice, pausa, reanudación y cancelación de mensajes.
- `SET all DEBUG`.

agrega saltos de proceso, así que queda como respaldo para usar cualquier módulo instalado, no como camino principal.

## spiel

interfaz `org.freedesktop.Speech.Provider`:

- método `Synthesize`, entra pipe_fd: `h`, text: `s`, voice_id: `s`, pitch: `d`, rate: `d`, is_ssml: `b`, language: `s`, sale nada.
- propiedad `Voices`, tipo `a(ssstas)`.
- propiedad `Name`, tipo `s`.

el proveedor escribe el audio en un descriptor que le pasa el cliente. orca lo soporta como experimental. blindtext puede ser cliente, para usar cualquier proveedor, y también proveedor, para ofrecer sus voces a otras aplicaciones.

## velocidad alta

un usuario experto escucha muy rápido. las voces neuronales se degradan cuando se comprimen con su parámetro de duración, `length_scale` en piper. el plan contempla tres niveles: duración del modelo, estiramiento en tiempo sobre el audio, y cambio automático a espeak-ng por encima de un umbral.

## fonemas y licencia

espeak-ng es gpl. enlazarlo en proceso obliga a que blindtext sea compatible con gpl-3.0. la alternativa de fonemizador propio queda como investigación aparte. ver decisiones.

## Salud al recuperar la salida

Restablecer_salida reutiliza el centinela con ajustes iniciales temporales y descarta su PCM; reaplica los confirmados solo tras éxito, incluido volumen cero. SaludRecuperacion conserva causa y es fatal para el trabajador, sin otro ciclo de inicialización. No se supervisan continuamente los datos después de cada comprobación ni se interrumpe C bloqueado por el límite de muestras. Contrato en [decisión0042](../decisiones/0042-salud-pcm-recuperacion.md).

### Consulta de parámetros actuales

La decisión0045 incorpora consultar_parametros(&mut MotorEspeak) y consultar_parametros_preparacion(&mut PreparacionEspeak). Ambas leen espeak_GetParameter con current=1 y devuelven ParametrosActualesEspeak, con velocidad(), tono() y volumen() como i32 observados. No son comandos AjusteEspeak ni confirmaciones del trabajador; no se aplican ni validan como nuevas solicitudes. La instantánea propia conserva sus valores tras cambios y cierre. El préstamo mutable, el hilo dueño y la guardia Reentrada excluyen usar este recorrido durante síntesis/callback. No recupera un motor parcial ni promete coherencia contra llamadas C ajenas al contrato exclusivo. No hay caller productivo ni se cierra f10.001.

### Selección explícita durante preparación

Desde la decisión0046, seleccionar_voz(self, &VozEspeak) consume la preparación y solo la devuelve después de comprobar identidad exacta de GetCurrentVoice, frecuencia y PCM con señal. Admite etiquetas es-419/en-us y nombres ASCII/identificadores de hasta39bytes, sin variantes + o rutas. Un nombre ambiguo en el snapshot visible se rechaza; una colisión oculta del backend se detecta después de C por discrepancia de identidad. Todo error consume el dueño y deja reclamado el ciclo. El snapshot original sobrevive a las consultas C.

La recuperación de una selección confirmada reusa su nombre propio y comprueba nombre/identificador antes del centinela; conserva los ajustes confirmados, incluido volumen cero. El camino Inicial conserva la política previa es-419. No hay cambio dinámico del motor adoptado, selección automática por idioma, soporte de todo el catálogo ni garantía de que la sonda a sea válida para todas las voces. No se cierra f10.001 ni f15.015.
