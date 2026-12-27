# 0038: emojis con nombres CLDR y grupos conservadores

Fecha: 2026-11-14. Escala: funcionalidad y refactor del recorrido de normalización existente.

Se fijan Emoji 18.0 y CLDR 49 en español, este último al commit96e54b273d2da4ec6fbad350ba19ff23fa24a588. Las fuentes, hashes, tamaños, avisos y licencia Unicode-3.0 se conservan en recursos/unicode. El catálogo se regenera sin red: solo TTS explícitos o derivados de los XML y secuencias exactas de emoji-test. Se quita FE0F al consultar las claves CLDR durante la generación, conservando cada variante exacta en el catálogo. No se inventan nombres ni se aplica normalización de Unicode en runtime.

El catálogo contiene 5244 secuencias: 3963 fully-qualified, 1029 minimally-qualified, 243 unqualified y nueve componentes. Todas tienen TTS en las fuentes fijadas. El máximo de 35 bytes corresponde al catálogo, nunca limita una entrada arbitraria. La licencia y los avisos indican que los datos se transformaron; el código del proyecto conserva su licencia.

Se usa unicode-segmentation1.13.3 exacto, con tablas Unicode17, y propiedades GCB18 generadas para agrupar conservadoramente uniones desconocidas. No se declara una implementación completa de UAX29 Unicode18. El estado del borde es incremental, ignora extensiones al conservar el último significativo y respeta controles. Un grupo desconocido con componentes actuales o estructura protegida se escribe íntegro, sin volver a reconocer sus componentes; no hay promesa para todas las secuencias futuras.

La búsqueda exacta devuelve un nombre estático. Las secuencias conocidas iguales se resumen al alcanzar el umbral existente con el mismo formato de repetición. Las desconocidas quedan literales. Los tokens ASCII no requieren segmentación, pues todas las secuencias del corpus fijado tienen bytes no ASCII. Esa salida rápida es una decisión de implementación, no una medición de latencia.

Se conservan la prioridad de diccionarios y sus silencios y los contextos explícitos de direcciones. Los núcleos con @, / o barra inversa conservan el recorrido anterior antes de procesar emojis. En otros tokens mixtos se nombran emojis y se normalizan fragmentos ordinarios con contexto nominal aislado: 1😀 casa no infiere concordancia atravesando el emoji; 1.2😀 conserva 1.2 y nombra el emoji. Los nombres CLDR se escriben sin normalización recursiva.

Se divide el normalizador en módulos pequeños, reduciendo deuda sin trasladar funciones grandes intactas. Las pruebas incluyen todo el corpus, contexto, desconocidos largos, errores del escritor, repetición y reservas con control positivo. verificar ejecuta el emisor compilado y un oráculo que lee los XML y el corpus independientemente del generador. No demuestra inteligibilidad, sonido físico, nombres de todos los símbolos Unicode ni un lector cotidiano compuesto. Evidencia y reproducción en docs/revisiones/2026-11-14-emojis.

Revertir: retirar módulos/datos de emojis, dependencia y su integración, conservando la separación de formatos y los contratos del normalizador. No se alteran servicios, dispositivos o preferencias del usuario.

Fuentes primarias: [Emoji18.0](https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt), [CLDR49](https://www.unicode.org/Public/cldr/49/), [GCB18.0](https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakProperty.txt) y [unicode-segmentation1.13.3](https://docs.rs/unicode-segmentation/1.13.3/unicode_segmentation/).

Actualización 1.01.85: antes de segmentar, un filtro de condición necesaria busca candidatos del corpus, extensiones GCB, prefijos y FE0E. Si no aparece ninguno se conserva el recorrido ordinario, incluso con acentos precompuestos. Las clases conservadoras protegen uniones desconocidas; se comparan 2744 combinaciones contra el agrupador anterior y se mantiene el oráculo del corpus completo. La medición de tres frases sin emojis está en [costo de normalización](../mediciones/2026-11-14-costo-normalizacion/README.md); no mide latencia del lector ni el costo de entradas con emojis.
