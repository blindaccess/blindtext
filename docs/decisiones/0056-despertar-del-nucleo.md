# 0056: el núcleo comparte CPU con quienes lo despiertan y pide una porción corta

Escala: f11.029, sobre el lazo de `diagnostico hablar-foco` (el esqueleto del hilo del núcleo) y la decisión 0050, que sigue vigente: un solo punto de espera, sin sondeo. Medición en `docs/mediciones/2026-11-17-despertar-100us.md`.

## Problema

El despertar del lazo medía p99 de 152 a 158 µs en la VM, contra un objetivo de 100 µs. El costo no está en el código del despertar sino en sacar del reposo a una CPU ociosa: con los dos hilos en la misma CPU el despertar baja a unos 4 µs de mediana. En la VM, una vCPU ociosa ejecuta `HLT` y el núcleo físico del anfitrión baja a C6, C8 o C10 (170 a 230 µs de salida declarada en el i5-1240P); cuanto más tiempo lleva ociosa, más cuesta.

## Decisión

1. Afinidad, modo `nucleo` por omisión (`--afinidad nucleo|con-voz|no`, `--cpu-nucleo N`): el hilo del lazo se fija a una CPU (por omisión la última permitida) antes de crear el hilo de entrada y el del bus, que la heredan. Quien despierta al lazo ya está corriendo en esa CPU, así que no hay CPU ociosa que despertar. El trabajador de voz no se fija: con la voz adentro la síntesis no corre en paralelo con el lazo y el bus, y la cola del primer PCM empeoró (p95 de 558 a 713 µs, p99 de 696 a 1.169 µs). El hilo de audio de PipeWire nace con la máscara original: no es nuestro.
2. Porción propia de 100 µs (`--porcion-us`, `ffi_linux::pedir_porcion_del_hilo`, `sched_setattr` con `sched_runtime`, sin privilegios desde Linux 6.12): la piden el lazo, el bus y la entrada (se hereda). Fijar a una CPU tiene un riesgo: si otro proceso la ocupa, el planificador EEVDF con `RUN_TO_PARITY` lo deja agotar su porción (2,1 ms en la VM) antes de correr al que despierta. Con una porción más corta y `PREEMPT_SHORT`, el lazo lo desaloja. Con un kernel sin porciones propias (`EINVAL`) se sigue sin ella.
3. Sin giro por omisión (`--giro-us 0`). La espera adaptativa queda implementada y probada (`concurrencia::PoliticaEspera`: gira solo con voz en curso o con una orden dentro de `--ventana-giro-ms`, y como mucho `giro` por racha sin trabajo), pero en el lazo real no bajó el p99 del despertar por el bus y duplicó la CPU con voz continua.

Resultado en el lazo real (VM): despertar por el bus de p50 55 / p95 147 / p99 167 µs a p50 16 / p95 48 / p99 77 µs, con la misma CPU de proceso (27 a 30 ticks por serie con voz, 0 a 2 en reposo).

## Descartado

- Giro (50 y 200 µs): solo atrapa los avisos que llegan mientras gira. Los cambios de foco llegan cuando el lazo lleva milisegundos ocioso entre ciclos de audio, así que el despertar por el bus no mejoró (p99 187 y 309 µs) y la CPU con voz subió de 30 a 38 y 64 ticks por serie. Mejora el primer PCM con 200 µs (p95 de 558 a 194 µs), a costo de duplicar la CPU.
- `SCHED_FIFO`: sin privilegios no está (`RLIMIT_RTPRIO` 0). Medido con `sudo chrt`, no cambia el p99 (152 µs): la prioridad no saca antes a la CPU del reposo.
- Futex propio en `concurrencia` en vez de `park`/`unpark`: `park` ya es un futex en Linux, y con los hilos en la misma CPU el despertar entero cuesta 4,5 µs de mediana. No hay nada que ganar ahí.
- Cambiar el anfitrión (`halt_poll_ns`, `intel_idle.max_cstate`, `idle=poll`) o el invitado (`cpuidle_haltpoll.force=1`): no se toca. Queda como opción documentada en la medición.

## Lo que no resuelve

El primer salto de cada cadena sigue pagando el reposo: el kernel despierta al hilo del bus (socket) o al de entrada (evdev) en una CPU que puede estar ociosa. La afinidad elimina el segundo salto (del hilo fuente al núcleo), no el primero. Eso solo lo arregla limitar el reposo de la CPU (PM QoS: `/dev/cpu_dma_latency` o `pm_qos_resume_latency_us` de la CPU del núcleo), que pide permisos; queda como punto propuesto para `infraestructura_sistema`.

Los números son de la VM (riesgo r08). Que compartir CPU evita despertar otra CPU ociosa vale en cualquier máquina con estados de reposo profundos; cuánto se gana en hardware real no se midió.

## Revertir

`--afinidad no --porcion-us 0` vuelve al comportamiento de la decisión 0050. Para quitarlo del código: sacar `Afinidad`, `pedir_porcion` y sus llamadas de `montaje::montar`.
