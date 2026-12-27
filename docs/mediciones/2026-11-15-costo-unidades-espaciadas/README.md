# Costo del scanner de unidades espaciadas

Se comparó el normalizador de v1.01.90 (3b7f23b) con tres candidatos antes de integrar. Todos usan Rust1.100.0 en la misma VM x86_64 y el ejemplo existente costo_normalizacion, sin modificar sus tres entradas, opciones o salidas. No se comparan estas cifras absolutas con mediciones históricas de Rust1.99.1.

## Protocolo y conservación

Cada serie ejecuta cuatro procesos por variante en ABBA/BAAB: base1,candidato1,candidato2,base2; candidato3,base3,base4,candidato4. Cada proceso descarta100calentamientos por caso y guarda1000muestras calientes por caso,1000controles vacíos y la primera llamada real aparte. Son ocho procesos por serie y24en total. El analizador conserva procesos separados, dos por archivo de análisis; no se agrupan muestras ni se resta el control de intervalo vacío. El runner rechaza -O y verifica explícitamente igualdad de declaraciones/resultado en los ocho CSV.

Se compila antes de medir, en perfil medicion heredado de release, con dos trabajos, incremental0 y targets independientes; cerrojo compartido, nice19 e IOidle. Las fuentes elegidas, hashes de cada archivo y tar, compilador, entorno acotado, CPU, carga, binarios y CSV constan en fuentes.json y procedencia.json de cada serie. La selección incluye código/configuración consumidos por el ejemplo y su analizador histórico; no pretende representar el árbol completo del proyecto. No se incluyen tarballs, binarios ni logs de compilación. Su hash/ubicación de trabajo se conserva solo como procedencia.

El mismo ejecutar.py (SHA25637f07912b927e37e47f22ced0c463bc43e92fe608932abb39a001d8ad8d9aa33) orquestó las tres series. Para repetir, reconstruir los archivos seleccionados de cada revisión, situarlos en base/candidato, conservar el esquema fuentes.json y usar un directorio sin resultados previos y un target externo propio.

## Serie inicial: e9fe751

El primer scanner volvía a tokenizar la mirada siguiente y la consulta del contexto. Las tres familias mostraron medianas consistentemente mayores dentro de esta serie y se detuvo la integración. Rangos entre sus cuatro procesos, ns, como p50 / p95 / p99:

- Simple: base792–800 /816–938 /840–1019; candidato964–981 /1002–1026 /1174–1253.
- Formatos: base1173–1183 /1209–1385 /1234–1515; candidato1461–1474 /1512–1558 /1790–1894.
- Identificadores: base1237–1245 /1277–1469 /1327–1590; candidato1381–1395 /1418–1481 /1696–1811.

## Cursor con mirada conservada: 8d1e965

Se mantiene pendiente el token ya leído, sin reanalizarlo al rechazar una pareja ni buscar otra vez el contexto. Se descarta pronto un núcleo incompatible con entero ASCII. Rangos p50 / p95 / p99, ns:

- Simple: base787–804 /808–833 /933–973; candidato805–816 /838–973 /958–994.
- Formatos: base1175–1192 /1203–1225 /1391–1442; candidato1232–1249 /1283–1487 /1462–1508.
- Identificadores: base1237–1258 /1273–1317 /1455–1518; candidato1212–1220 /1257–1448 /1441–1472.

Quedó un incremento pequeño pero consistente de la mediana del caso de formatos y se añadió un descarte previo para palabras ASCII.

## Prefiltro de palabras: 4aff2d7

Una letra ASCII inicial no puede abrir una cantidad ni su puntuación externa: esos tokens evitan calcular límites dos veces. La validación completa de cantidades/unidades y la prioridad de diccionarios siguen siendo las mismas. La preclasificación quedó en un predicado propio para respetar CC≤10, sin excepciones. Rangos p50 / p95 / p99, ns:

- Simple: base782–797 /814–934 /948–957; candidato780–789 /816–827 /941–949.
- Formatos: base1166–1191 /1204–1393 /1420–1449; candidato1196–1212 /1243–1261 /1429–1493.
- Identificadores: base1228–1244 /1267–1465 /1481–1500; candidato1149–1160 /1186–1205 /1369–1409.

La serie final ya no muestra el incremento grande del primer candidato. Simple tiene medianas solapadas; formatos conserva una mediana algo mayor (aproximadamente25ns al comparar centros de rangos, sin tratarlo como estimador estadístico); identificadores muestra medianas menores en estos procesos. Se acepta este costo acotado del nuevo reconocimiento y se conservan todos los datos. Cuatro procesos por variante no acreditan significancia estadística ni ausencia de regresiones para cualquier texto.

## Alcance

Estas oraciones no contienen unidades: se observa el efecto del scanner sobre el recorrido ordinario, no el costo de expandir cantidades espaciadas. El contrato y las asignaciones Rust de las nuevas formas se comprueban aparte con pruebas nativas. No se mide latencia de tecla, lector completo, audio físico ni inteligibilidad. No se acredita un punto por la comparación. Los JSON de resumen derivan de los CSV conservados y no reemplazan los resultados por proceso.
