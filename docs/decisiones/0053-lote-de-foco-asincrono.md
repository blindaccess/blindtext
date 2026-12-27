# 0053: el lote de foco no frena el primer audio y el último foco gana

Escala: f06.033 y f11.030, sobre el lazo de `diagnostico hablar-foco` y `infraestructura_atspi`. Puntos del plan en `docs/plan/f06-espejo-local-del-arbol.md` y `docs/plan/f11-primer-lector-usable.md`.

Decisión: la presentación de un foco va en dos tiempos y el lote de pedidos que completa el espejo deja de estar en el camino del primer audio.

- El primer tiempo se arma con lo que el espejo ya sabe del objeto (nombre y rol, frescos) y se manda a voz apenas llega el foco. No consulta al bus.
- El lote se pide con `ServicioEspejo::iniciar_lote_foco` y avanza con `avanzar_lote_foco`, que no bloquea: manda lo que quepa, recoge lo que llegó y aplica cada respuesta al espejo. `cancelar_lote_foco` cancela lo que sigue en vuelo.
- Cuando el lote termina y su causa sigue vigente, el segundo tiempo (posición, estados y descripción) se agrega a la voz con `Prioridad::Encolar`, a continuación del primero y sin cortarlo. Si llegó otro foco, se descarta: el número de generación de la causa decide.
- Un foco nuevo corta la voz, cancela el lote pendiente del anterior y descarta su segundo tiempo. La máquina de esa decisión es `DosTiempos`, pura y probada aparte.
- Dentro de `infraestructura_atspi`, `SesionBus` gana `iniciar_lote`, `continuar_lote`, `recoger_lote` y `cancelar_lote` con visibilidad del crate; `llamar_lote` (bloqueante) los usa por dentro y conserva su contrato y su plazo.

El lazo sigue durmiendo en un solo `park_timeout`, como fija la decisión 0050. Para que el resultado del lote lo despierte igual que un evento, el cliente d-bus registra el hilo que lo va a esperar con `ClienteLazo::registrar_consumidor`, y el lazo del bus hace `unpark` de ese hilo cuando deja resultados, además de avisar por el descriptor.

Excepción registrada en la lista congelada: `ClienteLazo` pasa de diez a once métodos públicos (`registrar_consumidor`). Motivo: es el único camino para que un dueño que duerme en `park_timeout` se entere de un resultado sin sondear ni esperar el descriptor, que es lo que prohíbe la decisión 0050; el registro se escribe una vez y después solo se lee. El resto del lote quedó con visibilidad del crate o en tipos nuevos, para no crecer los métodos públicos de `SesionBus` ni de `ServicioEspejo`. Se achicó la lista congelada con las entradas que dejaron de existir al dividir el lote bloqueante.

Consecuencias: el primer audio ya no espera el plazo del lote; el segundo tiempo puede no decirse nunca si los focos se suceden más rápido que el bus, y eso se cuenta en `segundos_descartados`. `lote_foco` bloqueante sigue disponible para los comandos que necesitan el espejo completo antes de seguir. Los archivos nuevos (`servicio/lote.rs`, `servicio/planificacion.rs`, `sesion/lote.rs`, `hablar_foco/lazo/lote.rs` y `hablar_foco/dos_tiempos.rs`) mantienen los topes de tamaño.

Revertir: quitar el registro del consumidor y el avance no bloqueante del lazo, y volver a llamar `lote_foco` antes de armar la frase, como antes de esta decisión. La excepción de `ClienteLazo` se retira junto con el método.
