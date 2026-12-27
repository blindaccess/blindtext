# 0043: consulta exacta de idiomas en el snapshot de voces

Fecha: 2026-11-15. Escala: ampliación acotada de f10.001.

El catálogo de la decisión0039 ya posee los metadatos Rust, pero obligaba al consumidor a recorrer manualmente las listas de idiomas. Se agrega `CatalogoVocesEspeak::por_idioma`, sin abrir otro ciclo C ni elegir una voz. La frontera devuelve el tipo nominal prestado `CoincidenciaIdiomaEspeak`, con acceso a voz y entrada de idioma. No se transportan pares anónimos entre consumidores públicos.

Se compara la etiqueta completa como UTF-8 exacto: no se aplica BCP47, cambio de mayúsculas, normalización Unicode, prefijos, recorte ni reemplazos regionales. Vacía o desconocida da un iterador vacío. Se devuelve cada par voz/idioma coincidente en orden del snapshot, incluyendo repeticiones y prioridades originales; una prioridad menor es preferible según el backend, pero este método no clasifica ni selecciona. La etiqueta y el catálogo quedan prestados durante el uso del iterador. Las referencias no dependen de la biblioteca C ni del motor: el snapshot puede consultarse tras la adopción y destrucción del motor.

La consulta solo recorre las vistas existentes y no llama C ni crea colecciones. La comprobación nativa de asignaciones Rust cubre crear el iterador, recorrer coincidencias, inspeccionar metadatos y consultar ausentes/vacío; incluye control positivo del instrumento y se repite antes y después del cierre. Resultados reales, aún pendientes al escribir esta decisión, se registran en docs/revisiones/2026-11-15-consulta-voces-idioma. No se infiere latencia, asignaciones internas de C ni inteligibilidad.

La prueba sintética fija explícitamente entradas, orden, duplicados, identidad y prioridades; el ciclo nativo compara con un filtrado independiente del snapshot instalado y conserva parámetros y PCM posterior. No fija índices ni un orden de voces propio de la instalación. No añade otro Initialize/Terminate al proceso de prueba existente.

Se conserva la selección inicial es-419. El método no declara sanos los datos de las voces enumeradas ni cambia los ajustes confirmados o la recuperación r18. Selección dinámica, preferencias por idioma, fallback, nuevos parámetros y consumidor productivo siguen pendientes. F10.001 no se cierra, sin puntos nuevos.

Revertir: retirar por_idioma, CoincidenciaIdiomaEspeak y sus reexportaciones y pruebas; el snapshot propietario y el estado C no cambian.
