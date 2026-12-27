# 0045: valores actuales del backend eSpeak

Fecha:2026-11-15. Escala: ampliación acotada f10.001. No selección de voz ni caller nuevo.

Se expone espeak_GetParameter, que hasta ahora estaba cargado solo para pruebas, mediante dos funciones libres: consultar_parametros(&mut MotorEspeak) y consultar_parametros_preparacion(&mut PreparacionEspeak). No crece la cantidad de métodos de los tipos congelados. Ambas devuelven Result<ParametrosActualesEspeak, ErrorEspeak>. El tipo nominal contiene tres i32 privados con getters velocidad/tono/volumen; es una instantánea propia Copy sin punteros C. El préstamo mutable obliga a consultar sin operaciones simultáneas de la API segura; el motor mantiene su restricción de hilo. El guard de reentrada se comprueba antes de leer C.

La función privada común consulta tres IDs de ParametroEspeak::limites con current=1; no duplica IDs ni aplica ajustes. Los valores son observados de C, no comandos validados ni la caché confirmada de Rust. Se conservan como i32 incluso si un backend devolviera un valor ajeno a los rangos admitidos por AjusteEspeak: observar un valor extraño no se convierte en error de solicitud ni amplía el rango de los setters. No se modifica voz, salida, frecuencia, confirmados o parámetros. Es diagnóstico fuera del callback; no se promete atomicidad frente a consumidores C que violen la exclusividad.

Se extrae sin cambios de rangos/lógica AjusteEspeak, ParametroEspeak y AJUSTES_INICIALES a parametros.rs; la raíz congelada se reduce. Las funciones libres y el snapshot se reexportan como el resto de la API Linux. Un estado parcial tras recuperación fatal sigue sin ser reutilizable según el contrato previo; consultar no lo sanea ni añade selección dinámica.

La prueba nativa usa un único ciclo y un testigo independiente por libloading que llama directamente al símbolo C. Compara iniciales, ajustes220/42/0, recuperación conservando cero y retorno a volumen100, PCM con señal y snapshots antiguos después del cierre. El testigo se comparte con catalogo_real sin depender del API nuevo. La prueba de reentrada instala temporalmente un puntero no nulo que solo se compara, restaura TLS antes de afirmar y no inicializa otro motor. Resultados y límites en docs/revisiones/2026-11-15-parametros-actuales.

No se afirma rendimiento, ausencia de asignaciones C, soporte de otras voces ni lectura cotidiana. F10.001 sigue parcial. Revertir: retirar funciones/snapshot y sus reexports, volver a condicionar GetParameter a cfg(test) y conservar la extracción de ajustes si se desea; no cambia archivos o preferencias del usuario.
