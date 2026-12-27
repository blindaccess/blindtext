# Costo de importes espaciados

Base1.01.95,1e3695e, frente al candidato final. Runner protegido sin cambios, Rust1.100.0, perfil medicion/release, jobs2/incremental0/nice19/ioniceidle y cerrojo. Ocho procesos ABBA/BAAB, cuatro por variante;100calentamientos y1000muestras calientes por cada una de tres oraciones,1000controles vacíos y primera llamada aparte. Declaraciones/opciones/salidas iguales comprobadas; no mezclar muestras ni restar control.

Rangos de p50 por proceso:

- simple: base758–767; candidato785–790ns.
- formatos: base1165–1181; candidato1206–1211ns.
- identificadores: base1164–1167; candidato1172–1182ns.

Serie exploratoria, sin significancia estadística ni mejora universal acreditadas. CSV/JSON conservan p95/p99, primera llamada, carga y hashes de fuentes/binaries. No mide el costo de expandir importes espaciados ni audio/latencia del lector. Reconstruir base1e3695e y candidato funcional, verificar fuentes.json y ejecutar runner con raíz de variantes y target externo nuevo. Sin binarios o logs de compilación versionados. Hay costo residual en las tres entradas de esta serie; conservarlo como límite y objetivo de optimización posterior. Cargo clean de ambos targets aprobado, padres y dos copias binarias ausentes.
