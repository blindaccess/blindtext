# Normalización en la compuerta E4 de Debian

Tres procesos consecutivos del mismo binario con perfil Cargo `medicion`,
en Debian x86_64, Rust 1.100.0, VM 201. El verificador Linux de la revisión
de fuentes `2c08772` aprobó la compuerta E4. La tabla corresponde a la
tanda independiente archivada a continuación, ejecutada después de pasar
el verificador, con 1000 muestras calientes por frase en cada proceso.

| Frase | p95 mediano (ns) | p99 mediano (ns) |
| --- | ---: | ---: |
| Simple | 944 | 1092 |
| Formatos | 1271 | 1479 |
| Identificadores | 1307 | 1506 |
| Unidades | 394 | 434 |
| Importes | 269 | 291 |

El máximo de los p99 individuales fue 1530 ns. Las tres frases históricas
también pasaron sus límites provisionales en esta tanda. El verificador
exige E4 y registra los desvíos de la referencia histórica. La comparación
manual sigue aplicando el tope histórico por omisión.
[Resumen y control vacío](resumen.txt).
[Identidad del binario](binario.sha256).
[Reglas de la compuerta](../compuerta-normalizacion.md).

Los CSV se guardaron comprimidos. Para repetir el comparador, descomprimir
las tres corridas en un directorio temporal y usar sus rutas desde la raíz
del repositorio.

```sh
python3 -B scripts/compuerta_normalizacion.py comparar --ampliado corrida-1.csv corrida-2.csv corrida-3.csv
```
