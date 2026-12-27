# Compuerta incremental del estándar global

Esta herramienta adopta el estándar `estandar-clean` del 13 de noviembre de 2026.
No depende de la skill particular de Rust. Conserva el producto y sus contratos; activa
medidas mecánicas y congela exclusivamente la deuda del árbol Git `HEAD` existente.

## Ejecutar

El comando normal solo lee y verifica:

```sh
python3 scripts/estandar_global/verificar.py
python3 scripts/estandar_global/verificar.py --modo topes --json
python3 scripts/estandar_global/verificar.py --modo duplicacion
```

Devuelve 0 cuando aprueba, 1 cuando falla y 2 cuando falta el detector o la lista.
Una ausencia no equivale a una aprobación. `topes` incluye guías y glosario; `todos` es
el modo predeterminado. No instala herramientas, no compila y no modifica la lista.
La salida contiene causas, archivos y símbolos; nunca imprime cuerpos ni literales.

El detector es un binario independiente del producto. Versiones exactas y bloqueo
propio evitan agregar dependencias al workspace y fijan la gramática analizada.
Requiere Python 3.11 o posterior y el toolchain Rust del repositorio. Compilarlo:

```sh
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/estandar-global" \
  cargo build --locked --offline --manifest-path scripts/estandar_global/detector/Cargo.toml
python3 scripts/estandar_global/pruebas.py
```

`CARGO_TARGET_DIR` normal apunta al directorio padre; la herramienta agrega
`estandar-global/debug/estandar-global-detector`. En una instalación limpia,
`cargo fetch --locked --manifest-path scripts/estandar_global/detector/Cargo.toml`
prepara las dependencias antes del comando sin red. Nunca usar `cargo install` sin
versiones fijadas. El directorio de compilación queda dentro de `target` para su
limpieza habitual. El formato de esta herramienta se comprueba por separado:

```sh
cargo fmt --manifest-path scripts/estandar_global/detector/Cargo.toml --check
```

## Lista congelada y operaciones

`docs/estandar/congelado.json` registra revisión de origen, configuración, regla,
archivo, símbolo, medida y línea orientativa. La identidad no depende de la línea.
Se contrasta la propia lista con su versión en Git `HEAD`, y durante la adopción
inicial con el análisis de fuentes de `HEAD`: una edición manual no puede agregar
ni aumentar deuda ordinaria. Las excepciones deben conservar una decisión válida.
Se rechaza una infracción nueva, el crecimiento sobre la medida congelada y una
entrada cuyo incumplimiento ya desapareció. Mover líneas no crea deuda. Renombrar
un símbolo infractor exige corregirlo; el nombre viejo no ampara código nuevo.

La gestión admite únicamente tres operaciones explícitas:

```sh
python3 scripts/estandar_global/lista.py congelar
python3 scripts/estandar_global/lista.py achicar
python3 scripts/estandar_global/lista.py excepcion \
  --identidad '["regla", "archivo", "sujeto"]' \
  --motivo 'Motivo concreto para apartarse de esta regla' \
  --decision docs/decisiones/NNNN-excepcion-concreta.md
```

- `congelar` solo se ejecuta una vez. Analiza `git archive HEAD`; no mira cambios
  locales ni archivos nuevos. Rechaza una lista ya existente. La primera adopción
  debe hacerse antes de commitear los detectores o el refactor del recorrido.
- `achicar` elimina entradas corregidas y reduce medidas mejoradas; nunca agrega
  entradas ni aumenta un techo. Conserva el motivo de las excepciones vigentes.
- `excepcion` exige una infracción actual, motivo y decisión existente dentro de
  `docs/decisiones/`. Permite aceptar deuda nueva o aumentar un techo solo mediante
  esta operación explícita. La decisión explica regla, motivo, consecuencias y cómo
  revertirla. El comando no sustituye la revisión humana ni acepta excepciones
  automáticamente durante `verificar`.

La identidad exacta se obtiene combinando `regla`, `archivo` y `sujeto` del JSON de
verificación. Después de una mejora, correr `achicar`, revisar su diff y verificar.
No volver a congelar para aceptar cambios nuevos. Configuración y topes quedan
repetidos en el archivo congelado: cambiar silenciosamente el alcance o las reglas
hace fallar la comprobación. Cualquier cambio deliberado requiere decisión y revisión.

## Alcance y significado de las medidas

Se analizan archivos Rust versionados y nuevos sin ignorar dentro de `crates/`,
y los fuentes del propio detector. Se incluyen ejemplos, pruebas y plataformas
inactivas: se parsea sintaxis sin evaluar `cfg`. El código generado de
`crates/infraestructura_atspi/src/generado/` está excluido expresamente. No se
excluye un archivo por contener un comentario que diga que fue generado.

Los topes son:

- Archivo productivo: 400 líneas físicas, incluyendo documentación y líneas vacías.
  Se descuentan módulos y funciones con `#[cfg(test)]` exacto. Un archivo con
  atributo interno `#![cfg(test)]` exacto también queda fuera de este único tope;
  se comprueba el atributo del AST, nunca el nombre del archivo. Archivos en `tests`,
  `benches`, crates `pruebas_*` y el catálogo `mensajes` no tienen este tope.
  Las restantes reglas también cubren las pruebas; sus deudas anteriores se congelan.
- Funciones, métodos y closures: 50 líneas físicas desde la firma hasta el cierre.
- Parámetros: cinco argumentos explícitos, excluyendo `self`; no se ocultan dentro
  de un struct para eludir la regla. El detector no puede juzgar ese diseño.
- Constructores `new`, `nuevo`, `nueva`, `crear`, `construir`: siete inyecciones directas,
  medidas conservadoramente como argumentos explícitos. No infiere dependencias
  transitivas ni identifica semánticamente constructores con otros nombres.
- Métodos públicos: diez por identidad sintáctica de tipo en un archivo, acumulando
  sus bloques `impl` e ignorando argumentos genéricos y lifetimes para esa identidad.
  Incluye implementaciones de traits. No resuelve aliases ni reúne implementaciones
  repartidas entre archivos; esa parte exige revisión y resolución semántica externa.
- Complejidad estructural McCabe: máximo diez. Base uno, más cada `if`, `for`, `while`,
  operador `&&`, `||` o `?`; cada `match` aporta número de brazos menos uno y una
  decisión por guardia. Closures se miden aparte. `loop` sin condición no agrega una
  bifurcación. No se cuentan palabras dentro de comentarios, cadenas ni imports.

La complejidad se deriva del AST real de `syn`, no de expresiones regulares.
Esta convención no construye un grafo de flujo ni expande macros: el código dentro
de invocaciones de macros no aporta decisiones al contenedor. Los cuerpos `async`
se miden por separado, igual que los closures.
El compilador y las pruebas de arquitectura/comportamiento existentes siguen siendo
necesarios; esta herramienta no demuestra contratos tipados ni todas las fronteras.
El formato y el ancho de línea corresponden a `rustfmt`.

## Guías y glosario

Tipos, funciones, módulos en línea y controles `if`, `else`, `for`, `while`, `loop`,
`match`, `async` y closures con cuerpo de más de diez líneas requieren en su llave final
un comentario `// fin de nombre`. El nombre de función/tipo/módulo es su identificador;
los controles usan su palabra clave y un closure usa `closure`. En los `impl` se usa
el identificador del tipo, sin genéricos. Un comentario de otro cierre o un literal
con aspecto de guía no acredita la regla. Cuando la línea de la llave sigue con más
código (`} else {`, `}) {`), la guía vale adentro del bloque: sola en el renglón anterior
o al final de la última sentencia, que es lo que `rustfmt` conserva sin agregar líneas.
Bloques anónimos y macros no se interpretan como controles; la revisión completa las
guías que el AST no identifica.

La lista configurable central `GLOSARIO` de `scripts/estandar_global/comun.py`
contiene `Manager`, `Helper`, `Service`, `Controller`, `Utils`. Se rechazan esos
nombres exactos o como sufijo de declaraciones propias de tipos, traits, funciones
y métodos inherentes. No se examinan cadenas, imports ni nombres de miembros
requeridos por un `impl Trait`, porque podrían pertenecer a un contrato externo.
No hay resolución semántica de nombres externos ni revisión completa del vocabulario:
[el glosario del proyecto](../GLOSARIO.md) y la revisión siguen definiendo los términos.

## Duplicación y límites

Se comparan cuerpos completos de funciones y métodos tokenizados por `syn`/`quote`,
con nombres y literales conservados; los comentarios y el espaciado desaparecen.
Umbral: 80 tokens reales de `proc_macro2::TokenTree`, contados recursivamente.
Cada literal, identificador o puntuación cuenta uno; cada grupo aporta dos delimitadores
más sus tokens interiores. Los espacios dentro de una cadena no suman tokens.
Dos cuerpos idénticos disparan una entrada por símbolo. Su medida es la cantidad de
copias; agregar una copia aumenta todas las medidas del grupo y falla el trinquete.
El identificador del grupo usa SHA-256: no guarda el texto ni las teclas de un literal.

Esta compuerta detecta duplicación exacta sintáctica, no duplicación semántica, bloques
parciales ni cuerpos similares con nombres distintos. No decide si una semejanza es
conocimiento compartido o forma: esa decisión requiere revisión. El umbral y el
algoritmo forman parte de la configuración congelada. No equivale a afirmar ausencia
de duplicación fuera de ese alcance.

## Evidencia y mantenimiento

`pruebas.py` construye un árbol trampa en memoria con todas las reglas, y prueba
casos válidos, cadenas/comentarios, contratos externos, closures, traits, bloques
`cfg(test)`, crecimiento, entradas obsoletas y exclusión de WIP al congelar `HEAD`.
No requiere Linux, VM ni compilar el producto. Si falta el detector, ejecuta solo
las pruebas puras del trinquete, avisa que el árbol trampa se salteó y devuelve 2.

La lista inicial conserva deuda global; no acredita que todo el proyecto cumpla.
Al corregir un recorrido, borrar o reducir exclusivamente sus entradas y dejar
registrado qué permanece afuera. Nunca retirar comentarios para bajar una medida.
