# 0037: diccionarios por clave explícita

Fecha: 2026-11-14. Escala: funcionalidad sobre los módulos de diccionario existentes.

El normalizador ya admite dos índices y da prioridad al de aplicación. La carga TSV existente era de un solo archivo. Se incorpora una carga completa por claves explícitas y un registro de selección, conservando f15.018 parcial: no hay identidad persistente de aplicación demostrada ni llamada productiva al normalizador desde presentación. No se interpreta un nombre visible, PID, IdObjeto o ranura del espejo como clave persistente.

Dominio valida claves opacas de configuración de hasta 128 bytes UTF-8, sin espacios ni controles; no las normaliza. Limita a 32 perfiles y rechaza duplicados exactos con una validación común. Las claves no son rutas. Mensajes conserva los catálogos de errores y el registro de índices preparados. Infraestructura carga archivos con el parser TSV vigente, sin depender de mensajes.

La carga es un candidato propietario: global obligatorio y perfiles en orden de configuración. Se validan las claves antes de abrir archivos. Se conservan los límites individuales y se limita el contenido TSV agregado a 4 MiB. Ese límite corresponde al contenido, no a toda la memoria del proceso. Un error no devuelve carga parcial ni modifica una instancia anterior. Los errores conservan fuente global o índice de perfil y una clasificación cerrada para resolver el texto en el catálogo.

Los datos propietarios y los índices que los toman prestados son objetos separados. No se construyen estructuras autorreferenciales. La composición mantiene vivos los datos y prepara registros completos antes de usarlos. Una renovación se prepara fuera del camino rápido y el consumidor debe intercambiarla entre anuncios; este cambio no implementa intercambio concurrente ni libera datos desde callbacks.

El registro selecciona por clave exacta, sin reservas. Ausencia o clave desconocida restablece el índice vacío de aplicación y conserva el global. Las opciones restantes se preservan, aunque se reutilicen opciones de una selección anterior. El normalizador conserva prioridades, primera entrada duplicada, pronunciación vacía y espacios originales. Los contextos de dirección mantienen su comportamiento existente.

Las pruebas transversales cargan archivos reales, alternan perfiles y ausencia sin arrastre, miden reservas con control positivo y mantienen el registro anterior mientras falla o se prepara otro candidato. No acreditan identidad de una aplicación real ni foco, persistencia de configuración o lector cotidiano. Ver docs/revisiones/2026-11-14-diccionarios-aplicacion.

Revertir: retirar carga múltiple, claves y registro sin cambiar el parser de un archivo ni el normalizador existentes. No se modifican archivos de usuario, servicios o configuración del escritorio.
