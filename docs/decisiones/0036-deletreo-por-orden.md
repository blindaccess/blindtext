# 0036: deletreo completo bajo una orden de voz

Fecha: 2026-11-14. Escala: funcionalidad sobre dominio, catálogo e infraestructura de voz existentes.

Deletrear una cadena requiere enviar cada carácter por separado a eSpeak. SpeakKeyName interpreta una cadena de varias letras como nombre de tecla o texto, y repartir letras entre órdenes independientes puede agotar la cola y dejar el anuncio incompleto. TextToPhonemes produce una transcripción fonética y no sustituye un alfabeto de palabras.

Se admite el texto completo con una sola posición de cola, identidad y época, mediante iniciar_deletreo. Conserva el máximo de4096bytes UTF-8, rechazo de NUL, prioridades y errores de la admisión común. El vacío termina sin muestras. La función libre evita ampliar la API pública ya congelada de Espeak; no se agrega otra implementación para eludir el tope de métodos.

Solo hilo_voz recorre los escalares Unicode. En modo ordinario entrega cada escalar original a SpeakKeyName. En modo fonético busca la palabra en un catálogo estático validado y la sintetiza como texto; fuera del catálogo conserva el escalar y la ruta ordinaria. No normaliza Unicode ni agrupa grafemas: e seguido de un acento combinante son dos llamadas. No se garantiza que la voz instalada pronuncie todos los escalares.

Dominio valida tablas prestadas de hasta128entradas, nombres de hasta64bytes sin NUL ni controles y claves únicas ignorando solo mayúsculas ASCII. Mensajes entrega las26palabras del alfabeto OACI, con Alfa, Juliett y X-ray. No se inventan palabras para cifras, Ñ o letras acentuadas. La voz y el idioma conservan la configuración vigente; usar las palabras oficiales no acredita pronunciación aeronáutica.

Cada fragmento usa un arreglo local de65bytes. El bloque PCM parcial se comparte hasta terminar la secuencia y se publica un solo Fin. Antes de cada llamada C se consulta corte/época; el callback y la finalización también validan vigencia. Se conserva el primer resultado distinto de Terminada, sin continuar con letras posteriores ni publicar Fin después de detenerse. Los errores usan el descarte y la recuperación común del trabajador.

Se extraen la síntesis, su salida compartida y el despacho del trabajador a módulos pequeños sin duplicar la implementación de texto, teclas o fallos. El trinquete retira deuda corregida y no agrega excepciones. Las pruebas de contrato, reservas, llamadas reales y recuperación con retorno C forzado en un proceso propio se describen en docs/revisiones/2026-11-14-deletreo. Las reservas medidas pertenecen al hilo llamador; no incluyen la biblioteca C ni su trabajador. El PCM y la traza no acreditan inteligibilidad, salida física ni latencia del lector completo.

Fuentes primarias: [eSpeak NG1.52.0, speech.c](https://raw.githubusercontent.com/espeak-ng/espeak-ng/1.52.0/src/libespeak-ng/speech.c) y [FAA, alfabeto fonético OACI](https://www.faa.gov/air_traffic/publications/atpubs/aip_html/chap4_section_2.html).

Revertir: retirar la función de admisión, el modo Deletreo y los catálogos nuevos. Los módulos de salida y síntesis compartida pueden conservarse con sus pruebas para texto y teclas. No hay cambios de dispositivos, servicios ni ajustes del escritorio.
