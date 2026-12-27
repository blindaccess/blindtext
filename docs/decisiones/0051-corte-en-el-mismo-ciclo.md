# 0051: el corte y la frase nueva comparten el mismo ciclo de audio

Escala: f09.039 (y f01.027 para medirlo), sobre `infraestructura_audio` (`flujo/adelanto.rs`, `flujo/productor.rs`, `flujo/consumo.rs`) y el lazo de `diagnostico hablar-foco`. Medición en `docs/mediciones/2026-11-16-corte-mismo-ciclo.md`; el hallazgo de partida, en `docs/mediciones/2026-11-16-lazo-sin-sondeo.md`.

Problema: tras un corte, el anillo de audio seguía lleno de bloques obsoletos. La frase nueva no encontraba lugar hasta que el callback los descartaba en su próximo ciclo, y recién en el ciclo siguiente copiaba el primer bloque nuevo. «Orden a primer PCM» era bimodal (0,3 ms con la voz libre, 9 a 21 ms al cortar una frase) y entre el corte y el primer cuadro audible pasaban dos ciclos del grafo en vez de uno.

Decisión, en tres partes:

- El productor no escribe más audio vigente que un límite por delante del callback (`ProductorAudio::con_adelanto_maximo`, en muestras). Por omisión en `hablar-foco` son dos ciclos del grafo (2048 cuadros a 48 kHz, llevados a la frecuencia de la voz: 941 muestras a 22,05 kHz, 15 bloques de 64). La cuenta es fifo y sin cerrojos: bloques enviados menos el mayor entre los enviados al empezar la generación vigente y los recibidos por el callback, con un contador atómico que solo escribe el callback. Lo obsoleto no cuenta, así que tras un corte siempre hay lugar para la frase nueva. Al llegar al límite el productor levanta la bandera «esperando espacio» de f11.029 y el callback despierta al lazo, igual que con el anillo lleno.
- El callback, al ver la generación nueva, salta de una vez todos los bloques obsoletos (acotado por la capacidad del anillo) y en ese mismo ciclo copia los nuevos que ya estén. Esto ya lo hacía el bucle de `procesar`; ahora hay una prueba que lo exige y el código está en funciones de menos de 50 líneas.
- La voz vieja se apaga con la cola de fundido de `FundidoMono` (96 muestras, 4,4 ms a 22,05 kHz) y la nueva entra con la rampa simétrica en el mismo callback. El cruce por cero dura un par de muestras, no un ciclo. No se tocó `fundido_mono.rs`.

Resultado (VM, ciclo de 21,3 ms, tres series por lado): orden a primer PCM escrito pasa de p50 4,6 ms y p99 21,1 ms a 0,14 ms y 0,52 ms; orden a primer cuadro entregado, de p50 26,7 ms y p99 42,3 ms a 11,1 ms y 21,6 ms. La serie de control sin adelanto reproduce las cifras de antes, así que la mejora sale del límite. Detalle y lo no medido en la medición citada.

Consecuencias y límites:

- Con un límite chico, un lazo que tarde más de unos 40 ms en volver a escribir deja el anillo vacío y se oye un hueco (subcorrida). El límite es configurable (`--adelanto MUESTRAS`; cero lo quita) y la medición cuenta los callbacks parciales y los vacíos tras datos para vigilarlo. La prueba larga de diez minutos bajo carga no se hizo: queda pendiente.
- El límite no cuenta lo obsoleto: el anillo debe tener lugar para el límite de la frase vieja y el de la nueva. Con 128 bloques de 64 y un límite de 15 bloques entran siete cortes seguidos sin que el callback corra; después `escribir` vuelve a esperar al callback como antes.
- Si el flujo de pipewire está en pausa y no consume, una frase queda detenida a los dos ciclos de audio en vez de a los 0,37 s del anillo lleno. Es la misma espera por el callback, más corta.
- El contrato de `ProductorAudio::escribir` no cambia para quien no pide el adelanto. Con el adelanto, un prefijo aceptado (o `Ok(0)`) significa «espere al callback», como con el anillo lleno.

Revertir: `--adelanto 0` en la línea de comandos, o quitar la llamada a `con_adelanto_maximo` en `montaje.rs`; el resto del código es inerte sin el límite.
