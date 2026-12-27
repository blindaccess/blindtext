# Compuerta de normalización f15.024

El comparador independiente acepta tres CSV nuevos de `costo_normalizacion`.
Ejecutar el ejemplo una vez por archivo, con el perfil `medicion`, en serie,
con el mismo binario y sin compilar mientras dura la tanda. La línea base
provisoria corresponde a Linux x86_64 en la VM de pruebas. Las pruebas de
compatibilidad pueden ejecutarse en macOS.

```sh
cargo build --locked --profile medicion -p pruebas_extremo_a_extremo --example costo_normalizacion
padre_compuerta=$(mktemp -d)
python3 -B scripts/banco-normalizacion.py \
  target/medicion/examples/costo_normalizacion "$padre_compuerta/corridas"
```

El banco guarda el SHA-256 del binario, la salida de cada proceso y los CSV.
La opción `--historico` mide únicamente las tres frases originales. Si se
mide manualmente, usar `--ampliado` tanto en el ejemplo como en el comparador
para incluir unidades e importes espaciados. Cada archivo lleva su cabecera, las
configuraciones y resultados del corpus, la primera llamada al caso simple,
1000 controles vacíos y 1000 muestras calientes por cada frase. El orden de
frases de cada ronda se rota. El resultado esperado completo en UTF-8 se
coteja con el [manifiesto de la línea base](linea-base-normalizacion.toml).
Cada muestra se vincula a su caso por posición, cantidad de bytes y huella
FNV-1a de la salida declarada.

El comparador rechaza las secuencias calientes idénticas incluso si se copia
o reserializa un CSV. Los CSV históricos carecen de una identificación del
proceso, fecha y firma del binario. La frescura, independencia y procedencia
de los procesos dependen de quien ejecuta el banco. El SHA-256 en el
manifiesto identifica las fuentes históricas de referencia. La comprobación
del CSV certifica su consistencia y su correspondencia con el corpus
declarado. Las aserciones del ejemplo cotejan los bytes de cada invocación
antes de escribir los datos.

## Topes y referencia

- Se calcula p95 y p99 de cada frase y proceso por rango más cercano. Para
  cada percentil se compara la mediana de los tres procesos. La primera
  llamada y los percentiles de control vacío se imprimen aparte. Los tiempos
  del control se conservan sin restarlos.
- El límite de E4 es de 200.000 ns por frase. El plan fija el objetivo en p95.
  El comparador aplica el mismo límite a p99 para vigilar la cola de la
  distribución. La mediana de cada percentil puede igualar el tope.
  [Presupuesto de latencia](../plan/latencia.md#presupuesto-por-etapa).
- Para cada frase original se toma la parte entera de la mediana de los
  cuatro valores de cada percentil en la tanda de importes espaciados.
  Los cuatro hashes SHA-256 están en el orden de
  `candidato-1.csv` a `candidato-4.csv`.
  Serie original.
- El mayor exceso individual sobre esa referencia entre los 16 procesos
  finales de unidades decimales, compuestas, espaciadas e importes
  espaciados fue 271 ns. El tope de regresión suma un margen provisorio de
  350 ns a la referencia de cada frase y percentil.
  Unidades decimales,
  compuestas,
  espaciadas.
- Para unidades e importes espaciados, se usa la mediana de tres procesos
  de la tanda ampliada archivada el 23 de noviembre en Debian x86_64,
  obtenida con el perfil `medicion` y Rust 1.100.0. Los p95 y p99 son
  394 y 434 ns para unidades, y 269 y 291 ns para importes. El manifiesto
  registra la revisión medida, la huella del binario y los SHA-256 de
  `corrida-1.csv` a `corrida-3.csv` descomprimidos.
  [Tanda ampliada archivada](2026-11-23-normalizacion-e4/).

## Códigos de salida y alcance

En Linux, el paso de latencia de `scripts/verificar.sh` corre también el banco
ampliado de normalización con `--solo-e4`. En este modo, superar la referencia
histórica provisoria se informa como aviso. El presupuesto y la validez de
las muestras siguen siendo obligatorios. Al ejecutar el banco o el comparador
manualmente, la comparación histórica sigue siendo estricta por omisión.
Si falla la ejecución de normalización, el verificador informa dónde deja
los CSV y registros disponibles.

- 0 si las tres corridas son válidas y todos los percentiles pasan.
- 1 si hay datos inválidos, falta volumen en una corrida o se supera un tope.
- 2 si no se puede abrir un archivo o el uso del comando es incorrecto.

Ejecutar los controles del comparador con
`python3 -B scripts/pruebas-compuerta-normalizacion.py`. El paso de
arquitectura de `verificar` también corre estas pruebas. Las pruebas
reproducen las referencias desde los CSV archivados y alteran copias
descartables para comprobar los topes, datos mal formados y corridas repetidas.
