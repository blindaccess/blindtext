# 0103: topes congelados durante el renombrado al inglés

Fecha: 2026-12-10. Rama `ingles`.

## Regla afectada

El trinquete de `docs/estandar/congelado.json` solo admite achicar la deuda. Los topes de líneas por función y por archivo, la duplicación y el glosario del detector se miden sobre el código fuente.

## Motivo

El renombrado mecánico de identificadores, archivos y módulos al inglés no cambia la lógica. Los nombres ingleses del glosario suelen ser más largos que los españoles, y rustfmt parte en varias líneas sentencias que antes entraban en una. Con eso algunas funciones y archivos que ya estaban congelados crecen, y unas pocas funciones de pruebas pasan el tope por una o dos líneas. La huella de duplicación incluye los nombres, así que los pares ya congelados cambian de identidad sin cambiar de forma.

## Decisión

Las entradas que crecieron o aparecieron por este renombrado se registran como excepción con esta decisión como respaldo. Las entradas que dejaron de existir con el nombre anterior se quitan. No se agrega lógica ni se aceptan incumplimientos por otro motivo. Cuatro funciones de ejemplos y pruebas de extremo a extremo que pasaron el tope de Clippy por menos de cinco líneas llevan `#[allow(clippy::too_many_lines)]`, como ya hacen `domain/src/role.rs` y `messages/src/braille_roles.rs`.

## Consecuencias

La lista congelada vuelve a describir el código tal como está. Las excepciones quedan identificadas con su motivo y se achican igual que el resto al tocar cada recorrido.

## Reversión

Acortar los nombres de las funciones afectadas o partirlas hasta volver bajo el tope y correr `scripts/estandar_global/frozen_list.py achicar`.
