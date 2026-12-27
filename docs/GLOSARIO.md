# Glosario de Blindtext

- Dominio: reglas y valores puros del lector; sin tecnología ni entrada/salida.
- Aplicación: casos de uso y puertos que coordinan las reglas y los efectos.
- Infraestructura: adaptadores concretos para dispositivos y servicios.
- Presentación: traducción entre entradas/salidas externas y contratos de aplicación.
- Arranque: composición de los concretos; no es un localizador global.
- Puerto: contrato tipado requerido por aplicación.
- Corte: invalidación de voz y audio pendientes; no garantiza por sí sola un plazo audible.
- Captura: exclusividad de entrada. No usar «lectura pasiva» como sinónimo.
- Lectura pasiva: observación sin apropiarse de la entrada ni reinyectarla.
- Reinyección: emisión de teclas mediante un dispositivo virtual propio.
- Control: operación inmediata prestada al hilo de entrada; no es sinónimo de servicio general.
- Compuerta: comprobación que termina aprobada, fallida o salteada.
- Deuda congelada: incumplimiento anterior identificado y medido, que no puede crecer.

El código y sus comentarios se escriben en inglés. Evitar los comodines Manager, Helper, Service, Controller y Utils cuando se usan para nombrar piezas propias sin un rol concreto. Se conservan los nombres impuestos por contratos externos y el código generado; no se renombran rutas ni interfaces ajenas para satisfacer el glosario. El detector declara cuáles de estas reglas puede comprobar sin confundir nombres externos con propios.
