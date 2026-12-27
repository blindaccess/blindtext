# Costo de normalización sin unidades

Esta medición compara v1.01.85 con el candidato `2ea812db662a30388a462036ce8041840f904109`, usando el ejemplo existente de costo de normalización con entradas sin unidades. La procedencia y los hashes están junto a los datos en esta carpeta. Las entradas, opciones y salidas fueron iguales en las ocho corridas.

## Protocolo y resultados

Se ejecutaron cuatro procesos por variante en orden ABBA/BAAB: v1.01.85, candidato, candidato, v1.01.85; luego candidato, v1.01.85, v1.01.85, candidato. Cada proceso aporta 1000 muestras calientes por caso. Son cuatro réplicas de proceso y 4000 muestras por caso y variante; los bloques del analizador mantienen los procesos separados, sin agruparlos.

Rangos entre los cuatro procesos, en nanosegundos, expresados como p50 / p95 / p99:

- Simple: v1.01.85, 809–819 / 829–843 / 966–997; candidato, 810–816 / 827–981 / 846–998.
- Formatos: v1.01.85, 1186–1196 / 1218–1239 / 1412–1463; candidato, 1183–1193 / 1208–1435 / 1236–1487.
- Identificadores: v1.01.85, 1229–1250 / 1284–1301 / 1482–1502; candidato, 1229–1238 / 1271–1481 / 1338–1524.

Las medianas observadas son similares entre ambas variantes; no muestran un aumento consistente ni permiten afirmar una mejora. Los rangos p95 y p99 varían entre procesos. No se agrupan las corridas, no se resta el control de intervalo vacío y no se calcula significación estadística.

## Alcance y procedencia

El ejemplo mide normalización y copia al writer para tres entradas sin unidades. No mide el costo de analizar ni normalizar expresiones con unidades. El contrato de unidades y las reservas correspondientes se verifican aparte con pruebas nativas; esta comparación no es evidencia de esos contratos.

Cada proceso ejecuta 100 rondas de calentamiento que no se registran en el CSV; luego conserva 1000 mediciones calientes por caso, 1000 controles de intervalo vacío y la primera invocación real del proceso para el caso simple. La primera invocación se informa aparte porque incluye el estado inicial del proceso. El control se registra y no se resta de las muestras.

La comparación se hizo en la VM Linux x86_64 con perfil `medicion`; el compilador, el entorno, la carga, las prioridades, los hashes y los detalles de ejecución constan en `procedencia.json`. La compilación se completó antes de medir. Las cifras absolutas no se comparan con la tanda previa del costo de emojis: su entorno no es idéntico.

El candidato medido fue `2ea812d`. Después se hizo el ajuste `fa814a4`, que solo cambia un comentario Rustdoc y no lógica; esa revisión posterior no se midió por separado. Las fuentes archivadas para ambas variantes usaron la misma selección explícita de rutas: incluyen el código consumido por el benchmark y su configuración, y omiten documentos históricos que el benchmark no consume. `fuentes.json` enumera las rutas y hashes; estos archivos no representan ni pretenden acreditar el árbol Git completo.

`ejecutar.py` conserva la orquestación reproducible y `fuentes.json` sus entradas de procedencia. Para repetir la orquestación hacen falta los archivos de fuente archivados correspondientes y un destino vacío. No se incluyen los tarballs, binarios ni logs de compilación.

Esta evidencia documenta la comparación solicitada y no se cuenta como un nuevo punto del plan.
