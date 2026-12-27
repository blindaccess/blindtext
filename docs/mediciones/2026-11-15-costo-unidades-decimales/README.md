# Costo del normalizador al ampliar unidades decimales

Base1.01.93,236fed3, frente a tres candidatos Rust1.100.0 en la misma VM. Inicial:b83cec1; filtro intermedio y final conservados como unidades-*.rs, con hashes coincidentes con fuentes*.json. El resto del código consumido no cambió entre candidatos. No comparar valores absolutos con mediciones Rust1.99.1.

Se reutilizó ejecutar.py sin modificar (SHA25637f07912b927e37e47f22ced0c463bc43e92fe608932abb39a001d8ad8d9aa33). Por serie: ocho procesos ABBA/BAAB, cuatro por variante,100calentamientos y1000muestras calientes por cada una de tres oraciones,1000controles vacíos por proceso y primera llamada aparte. Total24procesos; no mezclar muestras ni restar el control. Compilación previa, perfil medicion/release, jobs2/incremental0/nice19/ioniceidle, bajo cerrojo. Mismos casos/opciones/salidas comprobados por el runner. No son oraciones con unidades ni una medición del recorrido decimal, audio o latencia del lector.

## Rangos de medianas por proceso

Rangos p50 en ns de los cuatro procesos por variante:

- Inicial: simple base766–799/candidato781–793; formatos1189–1228/1236–1251; identificadores1142–1170/1149–1167. El costo adicional en formatos motivó revisar el descarte.
- Filtro: simple772–790/793–796; formatos1201–1228/1214–1223; identificadores1148–1169/1208–1218. El filtro de longitud del token contiguo perjudicó identificadores en esta serie; descartado.
- Final: simple777–790/764–769; formatos1210–1221/1201–1212; identificadores1152–1164/1133–1142. Solo adelanta el rechazo del símbolo desconocido antes de validar la cantidad. Se eligió este candidato y se repitió toda la aceptación Linux con evidencia nueva.

Las medianas finales del candidato fueron menores para estas tres entradas. Son series exploratorias: no establecen significancia estadística, mejora universal o ausencia de regresiones en otros textos. CSV/JSON por bloque conservan p95/p99, primera llamada y variación; no convertir estos rangos en latencia del lector.

## Reproducción

Fuentes*.json enumera archivos y SHA256. Reconstruir base236fed3 y candidato inicialb83cec1; sustituir solo unidades.rs por la variante conservada para filtro/final. Los documentos de cierre no consumidos pueden diferir; los hashes describen el snapshot observado. Crear base/candidato, fuentes.json y target externo nuevos; ejecutar el runner con esas dos rutas. Conservar series desfavorables. Se versionan CSV/JSON/runner/fuentes, sin binarios o logs de compilación. Targets de ambas variantes y seis copias binarias de las tres series retirados; tamaños/método en la revisión de unidades-decimales. El runner histórico precreó sus directorios; para próximas compilaciones dejar que Cargo cree un target hijo nuevo con CACHEDIR.TAG.
