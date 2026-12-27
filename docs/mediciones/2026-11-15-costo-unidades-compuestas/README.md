# Costo al ampliar cuatro unidades compuestas

Base1.01.94,0be0f1a, frente al candidato con m²/m³/m/s/km/h. Rust1.100.0, mismaVM y ejemplo costo_normalizacion existente. Ocho procesos ABBA/BAAB, cuatro por variante;100calentamientos,1000muestras por cada una de tres oraciones,1000controles vacíos y primera llamada aparte. Compilación previa en perfil medicion/release, jobs2/incremental0/nice19/ioniceidle y cerrojo. Declaraciones, opciones y salidas de los ochoCSV idénticas verificadas. No mezclar muestras ni restar el control.

Rangos de p50 por proceso en ns:

- Simple: base764–766; candidato765–783.
- Formatos: base1195–1205; candidato1182–1200.
- Identificadores: base1131–1137; candidato1146–1165.

Hay un costo residual en identificadores en esta serie, conservado como limitación de la ampliación. No se afirma mejora global ni ausencia de regresiones. Los ocho procesos son exploratorios y no establecen significancia estadística. CSV/JSON preservan p95/p99, variación, primera llamada, fuente/compilador/carga y hashes. Estas oraciones no contienen unidades: no se mide el costo de expandir los nuevos símbolos, audio o latencia del lector.

El runner deriva del anterior con un cambio de preparación: exige que cada target hijo no exista y deja que Cargo lo cree con CACHEDIR.TAG. La comparación y sus casos no cambian; procedencia.json identifica el runner exacto. Fuentes.json conserva el snapshot y sus hashes; el cuerpo final unidades.rs coincide con el candidato verificado. Reconstruir base0be0f1a y el commit funcional de esta tanda, crear base/candidato/fuentes.json con un target externo vacío y ejecutar el runner con las dos rutas. No se incluyen binarios ni logs de compilación. Limpieza cargo clean aprobada:127,2MiB por variante, targets y padre ausentes; dos copias binarias retiradas. El cambio del runner dejó crear correctamente CACHEDIR.TAG a Cargo.
