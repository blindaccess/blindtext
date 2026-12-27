# 0034: señales de terminación confinadas al hilo

Fecha: 2026-11-14. F08.040 sigue parcial: el helper productivo todavía no captura teclados.

Se agrega una guardia Linux para HUP, INT, QUIT y TERM mediante signalfd no bloqueante y con cierre en exec. La máscara se bloquea en el hilo propietario antes de abrir recursos o crear hilos. El tipo no implementa Send ni Sync y rechaza otra guardia del mismo tipo en ese hilo; conserva la máscara previa y revierte el bloqueo si falla la creación. Todas las máscaras se inicializan completas antes de consultar: la envoltura de glibc puede escribir solamente los bits de señal del kernel, menos que el tamaño de sigset_t. Los códigos y estructuras provienen de libc, ya presente transitivamente y ahora dependencia directa solo en Linux.

No instala manejadores asíncronos ni altera disposiciones ignoradas. El llamador no puede mezclar otros gestores de máscara mientras la guardia vive y debe asegurar que hilos anteriores no reciban esas señales. Los recursos capturados se cierran antes de restaurar la máscara: una señal pendiente conserva su efecto anterior y puede terminar el proceso al desbloquearse. Drop vuelve a intentar la restauración si una restauración explícita falla.

La sonda crea un uinput propio, comprueba captura exclusiva, envía cada señal a un hijo propio y recaptura la misma fuente después de recolectarlo. HUP/INT/QUIT/TERM recorren cierre normal; KILL verifica liberación por cierre de descriptores del kernel, sin atribuir ejecución de Drop. SIGSTOP no termina el proceso y los fallos síncronos no admiten prometer limpieza. La validación del sysname virtual de la sonda no es autorización para un helper instalado ni protege de sustitución concurrente arbitraria.

Las regresiones comprueban máscara previa, señal pendiente, rechazo de guardia duplicada, reversión de error EMFILE, flags del descriptor y confinamiento del tipo. La sonda y el soporte de uinput no operan sobre hardware físico. La integración del lazo real del helper con captura, IPC y autorización sigue pendiente.

Fuentes primarias: [signalfd](https://man7.org/linux/man-pages/man2/signalfd.2.html), [señales de Linux](https://man7.org/linux/man-pages/man7/signal.7.html), [envoltura de glibc](https://github.com/bminor/glibc/blob/master/nptl/pthread_sigmask.c). Revertir: retirar el módulo y la sonda; el helper diagnóstico actual no depende de ellos.
