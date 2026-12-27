# 0029: estándar global y adopción incremental

Fecha: 2026-11-13. Estado: vigente; adopción incremental.

## Contexto

El usuario pidió aplicar estandar-clean en reemplazo de la skill de Rust y continuar Blindtext. El proyecto ya tiene contratos, pruebas de capas, verificación y colaboración entre agentes; adoptar el estándar no autoriza a cambiar contratos ni reorganizar todo el código.

## Decisión

El estándar global es la referencia principal junto con las reglas particulares de CLAUDE.md. La instrucción explícita del usuario reemplaza tanto el mandato previo de leer rust-clean como la indicación genérica de acompañar el estándar con la skill de lenguaje. No se elimina ni modifica ninguna skill global.

Se conserva la arquitectura Rust ya declarada: sin runtime asíncrono, unsafe solo en concurrencia/FFI y sin reservas, bloqueos ni registros en el camino rápido. Los errores técnicos internos son tipos del adaptador; los textos para la persona siguen en mensajes y se traducen en el borde. Los fallos recuperables no se convierten en éxito.

La adopción es por recorrido: inicialmente corte pasivo y reinyección. Un detector AST revisa topes y guías de cierre; una lista versionada congela incumplimientos de git HEAD anteriores a la adopción. El chequeo rechaza entradas nuevas, crecimientos y entradas ya corregidas; una excepción necesita motivo explícito y decisión. La detección tokenizada de duplicación es una medida estructural, no prueba de equivalencia semántica.

Verificar conserva un único punto de entrada y distingue aprobada (0), fallida (1) y salteada (2). Una compuerta salteada impide una integración. Los casos ignored de libtest ahora se informan como salteados, aunque Cargo devuelva cero; fuera de Linux solo pueden cubrirse con evidencia emitida por verificar Linux completo para el manifiesto SHA256 exacto de fuentes, recursos, bloqueos y reglas actuales. BLINDTEXT_EVIDENCIA_LINUX permite esa comprobación; una alta, baja o cambio invalida el artefacto. No se reutiliza evidencia de otro código ni hay una opción para fingir ejecución. El artefacto es evidencia operativa local, no firma ni autenticación del emisor. El formato y análisis preceden a arquitectura y comportamiento; luego se revisan dependencias y duplicación. No se afirma una regla comprobada si el detector no la cubre.

## Convenciones heredadas y límites

Se mantienen docs/arquitectura.md, el índice docs/decisiones.md, la bitácora previa de CLAUDE.md y los registros/evidencias por agente. La nomenclatura y dependencias especiales de mensajes/concurrencia/FFI siguen bajo las pruebas de arquitectura existentes. No se añade un segundo catálogo ni una segunda verificación.

La herramienta LSP no está disponible en esta sesión: se usan rg, el AST del detector y diagnósticos del compilador/Clippy. No equivale a haber consultado un servidor de lenguaje. Los topes y la duplicación mecánica iniciales se aplican a Rust, con alcance y exclusiones documentados por la herramienta; no se declara por eso conformidad automática de Bash, Python, interfaces o contratos externos.

Los registros completos de compilación quedan fuera de Git, en temporales de la sesión. Se versionan únicamente decisiones, resúmenes verificables y evidencia de comportamiento sin binarios ni salidas de compilación.

## Consecuencias y reversión

El código tocado debe achicar deuda sin alterar el contrato observable. El inventario del plan no aumenta por adoptar herramientas ni por compilar. Las nuevas verificaciones requieren un detector fijado por su archivo de bloqueo y deben poder reproducirse con el toolchain del proyecto.

Para revertir, retirar la llamada a las nuevas compuertas en un cambio explícito, conservar los registros y restituir la referencia anterior de instrucciones si el usuario lo pide. No borrar deuda para aparentar que fue corregida ni desactivar verificaciones silenciosamente.
