# 0054: bajo sobrecarga se descarta el segundo tiempo antes que atrasar el foco

Escala: f11.034, sobre el lazo de `diagnostico hablar-foco`. Relacionada con f11.030 y la decisión 0053.

Decisión: el lazo mide su propio atraso y, si pasa un umbral, omite los anuncios de prioridad baja antes que demorar el foco siguiente.

- El atraso es la diferencia entre la hora en que el lazo del bus recibió el evento (se sella al publicarlo en el canal de eventos) y la hora en que el núcleo lo procesa. No incluye la red ni el bus: mide al consumidor.
- El umbral es de 50 ms: unos dos ciclos y medio del grafo de audio de la VM (21,3 ms cada uno). Por debajo, el lazo está dentro de un par de ciclos y el detalle no molesta. Por encima, el foco ya llega tarde y agregarle texto demoraría el siguiente.
- Bajo sobrecarga el foco se dice igual, con su primer tiempo (nombre y rol, prioridad alta), y se omite su segundo tiempo (posición, estados y descripción, prioridad baja). El descarte se cuenta en `descartes_sobrecarga`, visible en la línea de cierre de `hablar-foco` y en `diagnostico latencia`.
- El lote de foco se sigue pidiendo: su resultado mantiene el espejo al día para el foco siguiente aunque no se diga ahora.

Excepción medida (2026-11-19, `docs/mediciones/2026-11-19-sobrecarga.md`): si el primer tiempo quedó vacío (el espejo no conocía el objeto), el segundo tiempo es el único anuncio del foco y no se omite, aunque haya sobrecarga: omitirlo lo dejaba mudo, contra f11.030. La regla vive en `omitir_segundo_tiempo`. El umbral de 50 ms se mantiene: los atrasos medidos fueron de 0,1 a 0,2 ms sin sobrecarga y de 97 a 99 ms con el núcleo detenido, sin valores intermedios. El atraso se mide sobre el evento de foco más nuevo de la tanda.

Aparte, un rechazo del motor de voz no puede dejar mudo al último foco: cuando `decir` o `continuar` devuelven `ColaLlena`, el texto de la causa vigente queda como pendiente único (reemplaza al anterior, reutiliza el búfer de la frase) y se reintenta en cada vuelta del lazo, que el trabajador de espeak despierta al procesar una orden. No hay sondeo: la vuelta ocurre porque algo avisó. El cierre espera a que no haya pendiente, con el mismo plazo de 5 s.

Consecuencias: bajo carga se pierde detalle, nunca el foco; los contadores `rechazos_cola`, `reintentos_ok`, `pendientes_reemplazados` y `descartes_sobrecarga` hacen visible qué se sacrificó.

Por qué la cola no se libera sola al cortar: el anillo de órdenes es de un productor y un consumidor, y el productor no puede retirar lo que ya encoló. Las órdenes cortadas siguen ahí hasta que el trabajador las procesa y las saltea, que es rápido, pero mientras el trabajador está dentro de una síntesis el anillo puede llenarse; además `admitir` limita los identificadores pendientes contra la tabla de descartes que consume el propio consumidor, y esa tabla también tiene tope. Hacer que una orden nueva reemplace a las encoladas pide un mecanismo de reemplazo (una ranura compartida de «última orden») y cambiaría la semántica de aceptación y corte del trabajador; quedó fuera de esta corrección.

Revertir: quitar el sello de recepción y el umbral y volver a decir siempre el segundo tiempo; quitar el pendiente y volver a contar `ColaLlena` como rechazo perdido.
